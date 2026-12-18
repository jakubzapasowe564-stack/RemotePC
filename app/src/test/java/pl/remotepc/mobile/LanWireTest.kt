package pl.remotepc.mobile

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertNull
import org.junit.Assert.assertNotNull
import org.junit.Test

class LanWireTest {
    @Test
    fun rediscoveryAcceptsTheLegacyReplyWithoutPairingProof() {
        val loopback = InetAddress.getByName("127.0.0.1")
        val pin = "ab".repeat(32)
        val worker = Executors.newSingleThreadExecutor()
        try {
            DatagramSocket(0, loopback).use { host ->
                host.soTimeout = 4_000
                val response = worker.submit {
                    val request = DatagramPacket(ByteArray(256), 256)
                    host.receive(request)
                    val query = String(request.data, request.offset, request.length, Charsets.US_ASCII)
                    val nonce = query.removePrefix("RPC2 ")
                    assertEquals(32, nonce.length)
                    val body = "RPC2 $nonce $pin ".toByteArray(Charsets.US_ASCII)
                    host.send(DatagramPacket(body, body.size, request.socketAddress))
                }
                val peer = LanWire.discover("", pin, "127.0.0.1", host.localPort)
                response.get(4, TimeUnit.SECONDS)
                assertEquals(pin, peer.pin)
                assertEquals("127.0.0.1", peer.ip)
            }
        } finally {
            worker.shutdownNow()
        }
    }

    @Test
    fun onlyNumericLocalIpv4AddressesAreAccepted() {
        for (ip in listOf("127.0.0.1", "192.168.1.1", "100.64.0.1", "172.16.0.1")) {
            assertNotNull(ip, LanWire.parseLocalAddress(ip))
        }
        for (ip in listOf("127.1", "localhost", "8.8.8.8", "100.128.0.1", "192.168.0.256", "::1", "192.168.1.1 ")) {
            assertNull(ip, LanWire.parseLocalAddress(ip))
        }
    }

    @Test
    fun copyLeavesTheNextMessageInTheStream() {
        val source = ByteArrayInputStream(byteArrayOf(1, 2, 3))
        val target = ByteArrayOutputStream()
        val progress = mutableListOf<Long>()
        LanWire.copy(source, target, 2) { progress.add(it) }
        assertArrayEquals(byteArrayOf(1, 2), target.toByteArray())
        assertEquals(listOf(2L), progress)
        assertEquals(3, source.read())
        assertThrows(EOFException::class.java) {
            LanWire.copy(source, target, 1) {}
        }
    }
}
