package pl.remotepc.mobile;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import java.util.*;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import javax.net.ssl.*;
import org.json.*;

final class LanWire implements Closeable {
    static final int PORT=47441, SERVER_PORT=47442, MAX_HEADER=128*1024;
    static final long MAX_FILE=5_000_000_000L;
    private static final SecureRandom RANDOM=new SecureRandom();
    final SSLSocket socket;
    final DataInputStream in;
    final DataOutputStream out;

    static String hex(byte[] b){
        char[] digits="0123456789abcdef".toCharArray(), chars=new char[b.length*2];
        for(int i=0;i<b.length;i++){chars[2*i]=digits[(b[i]&255)>>>4];chars[2*i+1]=digits[b[i]&15];}
        return new String(chars);
    }
    static String random(int n){byte[] b=new byte[n];RANDOM.nextBytes(b);return hex(b);}
    static final class Peer {
        final String ip,pin;
        Peer(String ip,String pin){this.ip=ip;this.pin=pin;}
    }
    static boolean local(InetAddress addr){
        return addr instanceof Inet4Address && (addr.isSiteLocalAddress()||addr.isLinkLocalAddress()||addr.isLoopbackAddress()||
                (addr.getAddress()[0]==100&&(addr.getAddress()[1]&192)==64));
    }
    static Peer discover(String code,String savedPin,String hint)throws Exception{
        return discover(code,savedPin,hint,PORT);
    }
    static Peer discover(String code,String savedPin,String hint,int port)throws Exception{
        String nonce=random(16);
        byte[] query=("RPC2 "+nonce).getBytes(StandardCharsets.US_ASCII);
        Set<InetAddress> destinations=new LinkedHashSet<>();
        if(!hint.isEmpty()){
            if(!hint.matches("[0-9]{1,3}([.][0-9]{1,3}){3}"))throw new IOException("Podaj lokalny adres IPv4 komputera.");
            InetAddress manual=InetAddress.getByName(hint);
            if(!local(manual))throw new IOException("Potrzebny jest adres w sieci lokalnej.");
            destinations.add(manual);
        }
        for(NetworkInterface net:Collections.list(NetworkInterface.getNetworkInterfaces())){
            if(!net.isUp()||net.isLoopback())continue;
            for(InterfaceAddress iface:net.getInterfaceAddresses())
                if(local(iface.getAddress())&&iface.getBroadcast()!=null)destinations.add(iface.getBroadcast());
        }
        destinations.add(InetAddress.getByName("255.255.255.255"));
        try(DatagramSocket udp=new DatagramSocket()){
            udp.setBroadcast(true);udp.setSoTimeout(350);
            long end=System.nanoTime()+3500000000L,nextSend=0;
            while(System.nanoTime()<end){
                if(Thread.currentThread().isInterrupted())throw new InterruptedIOException();
                if(System.nanoTime()>=nextSend){
                    for(InetAddress address:destinations){
                        try{udp.send(new DatagramPacket(query,query.length,address,port));}catch(IOException ignored){}
                    }
                    nextSend=System.nanoTime()+850000000L;
                }
                DatagramPacket p=new DatagramPacket(new byte[256],256);
                try{udp.receive(p);}catch(SocketTimeoutException e){continue;}
                if(p.getPort()!=port||!local(p.getAddress()))continue;
                String[] parts=new String(p.getData(),0,p.getLength(),StandardCharsets.US_ASCII).split(" ",-1);
                if(parts.length!=4||!parts[0].equals("RPC2")||!parts[1].equals(nonce)||!parts[2].matches("[a-f0-9]{64}"))continue;
                if(code.isEmpty()){
                    if(!parts[2].equals(savedPin))continue;
                }else{
                    Mac mac=Mac.getInstance("HmacSHA256");
                    mac.init(new SecretKeySpec(code.getBytes(StandardCharsets.US_ASCII),"HmacSHA256"));
                    byte[] proof=mac.doFinal((nonce+parts[2]).getBytes(StandardCharsets.US_ASCII));
                    if(!MessageDigest.isEqual(hex(proof).getBytes(StandardCharsets.US_ASCII),parts[3].getBytes(StandardCharsets.US_ASCII)))continue;
                }
                return new Peer(p.getAddress().getHostAddress(),parts[2]);
            }
        }
        throw new IOException("Nie znaleziono PC. Sprawdź kod, Wi-Fi i zaporę. Możesz też wpisać adres IP z okna RemotePC.");
    }

    LanWire(String ip,String pin)throws Exception{this(ip,pin,1800,7000);}

    LanWire(String ip,String pin,int connectTimeout,int readTimeout)throws Exception{
        this(ip,pin,PORT,connectTimeout,readTimeout);
    }

    LanWire(String ip,String pin,int port,int connectTimeout,int readTimeout)throws Exception{
        if(ip==null||!ip.matches("[0-9.]+")||!local(InetAddress.getByName(ip))||!pin.matches("[a-f0-9]{64}"))
            throw new IOException("Nieprawidłowa tożsamość PC.");
        X509TrustManager trust=new X509TrustManager(){
            public X509Certificate[] getAcceptedIssuers(){return new X509Certificate[0];}
            public void checkClientTrusted(X509Certificate[] c,String a)throws CertificateException{throw new CertificateException();}
            public void checkServerTrusted(X509Certificate[] c,String a)throws CertificateException{
                try{
                    if(c==null||c.length==0||!pin.equals(hex(MessageDigest.getInstance("SHA-256").digest(c[0].getEncoded()))))
                        throw new CertificateException("Certyfikat nie odpowiada sparowanemu komputerowi.");
                    c[0].checkValidity();
                }catch(NoSuchAlgorithmException e){throw new CertificateException(e);}
            }
        };
        SSLContext ctx=SSLContext.getInstance("TLS");
        ctx.init(null,new TrustManager[]{trust},RANDOM);
        socket=(SSLSocket)ctx.getSocketFactory().createSocket();
        try{
            socket.connect(new InetSocketAddress(ip,port),connectTimeout);socket.setTcpNoDelay(true);socket.setSoTimeout(readTimeout);
            socket.startHandshake();
            in=new DataInputStream(new BufferedInputStream(socket.getInputStream()));
            out=new DataOutputStream(new BufferedOutputStream(socket.getOutputStream()));
        }catch(Exception e){close();throw e;}
    }
    void send(JSONObject obj)throws Exception{
        byte[] bytes=obj.toString().getBytes(StandardCharsets.UTF_8);
        if(bytes.length>MAX_HEADER)throw new IOException("Za dużo danych.");
        out.writeInt(bytes.length);out.write(bytes);out.flush();
    }
    JSONObject reply()throws Exception{
        int size=in.readInt();
        if(size<2||size>MAX_HEADER)throw new IOException("Błędna odpowiedź PC.");
        byte[] data=new byte[size];in.readFully(data);
        JSONObject obj=new JSONObject(new String(data,StandardCharsets.UTF_8));
        if(!obj.optBoolean("ok"))throw new IOException(obj.optString("error","PC odrzucił operację."));
        return obj;
    }
    interface Progress { void update(long bytes); }
    static void copy(InputStream src,OutputStream dest,long size,Progress progress)throws IOException{
        if(size<0||size>MAX_FILE)throw new IOException("Limit transferu to 5 GB.");
        byte[] buffer=new byte[32768];
        long transferred=0;
        while(size>0){
            int n=src.read(buffer,0,(int)Math.min(size,buffer.length));
            if(n<0)throw new EOFException("Transfer przerwany.");
            dest.write(buffer,0,n);size-=n;transferred+=n;progress.update(transferred);
        }
        dest.flush();
    }
    public void close(){try{socket.close();}catch(IOException ignored){}}
}
