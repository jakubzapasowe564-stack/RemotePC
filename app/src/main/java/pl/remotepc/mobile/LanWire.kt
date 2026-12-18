package pl.remotepc.mobile

import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.Closeable
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.io.InterruptedIOException
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.NoSuchAlgorithmException
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import org.json.JSONObject

internal class LanWire @Throws(Exception::class) constructor(
    ip: String?,
    pin: String,
    port: Int,
    connectTimeout: Int,
    readTimeout: Int
) : Closeable {
    @JvmField val socket: SSLSocket
    @JvmField val `in`: DataInputStream
    @JvmField val out: DataOutputStream

    @Throws(Exception::class)
    constructor(ip: String?, pin: String) : this(ip, pin, 1800, 7000)

    @Throws(Exception::class)
    constructor(ip: String?, pin: String, connectTimeout: Int, readTimeout: Int) :
        this(ip, pin, PORT, connectTimeout, readTimeout)

    init {
        val address = parseLocalAddress(ip) ?: throw IOException("Nieprawidłowy lokalny adres PC.")
        if (!fingerprint.matches(pin) || port !in 1..65535) throw IOException("Nieprawidłowa tożsamość PC.")
        val trust = object : X509TrustManager {
            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

            override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {
                throw CertificateException()
            }

            override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
                val cert = chain?.firstOrNull()
                    ?: throw CertificateException("Certyfikat nie odpowiada sparowanemu komputerowi.")
                val digest = try {
                    MessageDigest.getInstance("SHA-256").digest(cert.encoded)
                } catch (error: NoSuchAlgorithmException) {
                    throw CertificateException(error)
                }
                if (pin != hex(digest)) {
                    throw CertificateException("Certyfikat nie odpowiada sparowanemu komputerowi.")
                }
                cert.checkValidity()
            }
        }
        val context = SSLContext.getInstance("TLS")
        context.init(null, arrayOf(trust), randomSource)
        socket = context.socketFactory.createSocket() as SSLSocket
        try {
            socket.tcpNoDelay = true
            socket.keepAlive = true
            socket.enabledProtocols = socket.supportedProtocols.filter {
                it == "TLSv1.2" || it == "TLSv1.3"
            }.toTypedArray()
            socket.connect(InetSocketAddress(address, port), connectTimeout)
            socket.soTimeout = readTimeout
            socket.startHandshake()
            `in` = DataInputStream(BufferedInputStream(socket.getInputStream(), BUFFER_SIZE))
            out = DataOutputStream(BufferedOutputStream(socket.getOutputStream(), BUFFER_SIZE))
        } catch (error: Exception) {
            close()
            throw error
        }
    }

    @Throws(Exception::class)
    fun send(obj: JSONObject) {
        val bytes = obj.toString().toByteArray(Charsets.UTF_8)
        if (bytes.size > MAX_HEADER) throw IOException("Za dużo danych.")
        out.writeInt(bytes.size)
        out.write(bytes)
        out.flush()
    }

    @Throws(Exception::class)
    fun reply(): JSONObject {
        val input = `in`
        val size = input.readInt()
        if (size !in 2..MAX_HEADER) throw IOException("Błędna odpowiedź PC.")
        val bytes = ByteArray(size)
        input.readFully(bytes)
        val reply = JSONObject(String(bytes, Charsets.UTF_8))
        if (!reply.optBoolean("ok")) {
            throw IOException(reply.optString("error", "PC odrzucił operację."))
        }
        return reply
    }

    override fun close() {
        try {
            socket.close()
        } catch (_: IOException) {
            // The connection is already being discarded.
        }
    }

    class Peer(@JvmField val ip: String, @JvmField val pin: String)

    fun interface Progress {
        fun update(bytes: Long)
    }

    companion object {
        const val PORT = 47441
        const val MAX_HEADER = 128 * 1024
        const val MAX_FILE = 5_000_000_000L
        private val randomSource = SecureRandom()
        private val fingerprint = Regex("[a-f0-9]{64}")
        private val dottedIpv4 = Regex("[0-9]{1,3}([.][0-9]{1,3}){3}")
        private const val BUFFER_SIZE = 65_536

        internal fun parseLocalAddress(input: String?): InetAddress? {
            if (input == null || !dottedIpv4.matches(input)) return null
            val octets = input.split('.').map { it.toIntOrNull()?.takeIf { n -> n in 0..255 } ?: return null }
            val address = InetAddress.getByAddress(octets.map { it.toByte() }.toByteArray())
            return address.takeIf(::local)
        }

        @JvmStatic
        fun hex(bytes: ByteArray): String {
            val digits = "0123456789abcdef"
            return String(CharArray(bytes.size * 2) { index ->
                val byte = bytes[index / 2].toInt() and 255
                digits[if (index % 2 == 0) byte ushr 4 else byte and 15]
            })
        }

        @JvmStatic
        fun random(size: Int): String = hex(ByteArray(size).also(randomSource::nextBytes))

        @JvmStatic
        fun local(address: InetAddress?): Boolean {
            if (address !is Inet4Address) return false
            val bytes = address.address
            val tailscaleRange = bytes[0].toInt() == 100 && (bytes[1].toInt() and 192) == 64
            return address.isSiteLocalAddress || address.isLinkLocalAddress ||
                address.isLoopbackAddress || tailscaleRange
        }

        @JvmStatic
        @JvmOverloads
        @Throws(Exception::class)
        fun discover(code: String, savedPin: String, hint: String, port: Int = PORT): Peer {
            val nonce = random(16)
            val query = "RPC2 $nonce".toByteArray(Charsets.US_ASCII)
            val destinations = discoveryAddresses(hint)
            DatagramSocket().use { udp ->
                udp.broadcast = true
                udp.soTimeout = 350
                val deadline = System.nanoTime() + 3_500_000_000L
                var nextSend = System.nanoTime()
                while (System.nanoTime() - deadline < 0) {
                    if (Thread.currentThread().isInterrupted) throw InterruptedIOException()
                    if (System.nanoTime() - nextSend >= 0) {
                        for (address in destinations) {
                            try {
                                udp.send(DatagramPacket(query, query.size, address, port))
                            } catch (_: IOException) {
                                // Other interfaces can still reach the peer.
                            }
                        }
                        nextSend = System.nanoTime() + 850_000_000L
                    }

                    val response = DatagramPacket(ByteArray(256), 256)
                    try {
                        udp.receive(response)
                    } catch (_: SocketTimeoutException) {
                        continue
                    }
                    val address = response.address
                    if (response.port != port || !local(address)) continue
                    val parts = String(response.data, response.offset, response.length, Charsets.US_ASCII).split(' ')
                    if (parts.size != 4 || parts[0] != "RPC2" || parts[1] != nonce ||
                        !fingerprint.matches(parts[2])
                    ) continue
                    val pin = parts[2]
                    if (code.isEmpty()) {
                        if (pin != savedPin) continue
                    } else {
                        val mac = Mac.getInstance("HmacSHA256")
                        mac.init(SecretKeySpec(code.toByteArray(Charsets.US_ASCII), "HmacSHA256"))
                        val proof = hex(mac.doFinal((nonce + pin).toByteArray(Charsets.US_ASCII)))
                        if (!MessageDigest.isEqual(proof.toByteArray(Charsets.US_ASCII),
                                parts[3].toByteArray(Charsets.US_ASCII))
                        ) continue
                    }
                    return Peer(address.hostAddress ?: continue, pin)
                }
            }
            throw IOException("Nie znaleziono PC. Sprawdź kod, Wi-Fi i zaporę. Możesz też wpisać adres IP z okna RemotePC.")
        }

        private fun discoveryAddresses(hint: String): Set<InetAddress> {
            val destinations = linkedSetOf<InetAddress>()
            if (hint.isNotEmpty()) {
                val manual = parseLocalAddress(hint) ?: throw IOException("Podaj lokalny adres IPv4 komputera.")
                destinations.add(manual)
            }
            for (network in NetworkInterface.getNetworkInterfaces()?.asSequence().orEmpty()) {
                if (!network.isUp || network.isLoopback) continue
                for (address in network.interfaceAddresses) {
                    val broadcast = address.broadcast ?: continue
                    if (local(address.address)) destinations.add(broadcast)
                }
            }
            destinations.add(InetAddress.getByName("255.255.255.255"))
            return destinations
        }

        @JvmStatic
        @Throws(IOException::class)
        fun copy(src: InputStream, dest: OutputStream, size: Long, progress: Progress) {
            if (size !in 0L..MAX_FILE) throw IOException("Limit transferu to 5 GB.")
            val buffer = ByteArray(BUFFER_SIZE)
            var transferred = 0L
            while (transferred < size) {
                val count = src.read(buffer, 0, minOf(size - transferred, buffer.size.toLong()).toInt())
                if (count < 0) throw EOFException("Transfer przerwany.")
                if (count == 0) {
                    val byte = src.read()
                    if (byte < 0) throw EOFException("Transfer przerwany.")
                    dest.write(byte)
                    transferred++
                } else {
                    dest.write(buffer, 0, count)
                    transferred += count
                }
                progress.update(transferred)
            }
            dest.flush()
        }
    }
}
