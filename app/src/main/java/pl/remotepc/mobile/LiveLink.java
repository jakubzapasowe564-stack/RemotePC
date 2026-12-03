package pl.remotepc.mobile;

import android.content.*;
import android.net.Uri;
import android.os.*;
import android.database.Cursor;
import android.provider.OpenableColumns;
import java.net.*;
import java.util.*;
import org.json.*;
import java.io.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;

final class LiveLink {
    private final MainActivity host;
    private final SavedDevices devices;
    private volatile SharedPreferences prefs;
    private final Handler timer=new Handler(Looper.getMainLooper());
    private final ExecutorService queue=Executors.newSingleThreadExecutor(), files=Executors.newSingleThreadExecutor();
    private final AtomicBoolean polling=new AtomicBoolean(),moving=new AtomicBoolean(),transfer=new AtomicBoolean(),pairing=new AtomicBoolean();
    private final AtomicBoolean syncBusy=new AtomicBoolean();
    private volatile boolean closed,visible,online,switching;
    private volatile int generation;
    private volatile LanWire wire, fileWire;
    private volatile boolean cancelled;
    private volatile int features;
    private volatile long fileLimit=32*1024*1024;
    private final ScheduledExecutorService wakeWorker=Executors.newSingleThreadScheduledExecutor();
    private volatile long wakeUntil;
    private final Runnable tick=new Runnable(){public void run(){if(visible&&!closed){poll();timer.postDelayed(this,5500);}}};
    LiveLink(MainActivity host){
        this.host=host;devices=new SavedDevices(host);prefs=devices.prefs(devices.active());
        features=prefs.getInt("features",0);
        fileLimit=prefs.getLong("limit",32*1024*1024);
    }
    boolean paired(){return prefs.contains("token");}
    boolean usable(){return paired()&&online&&!switching;}
    boolean server(){return "server".equals(get("role"));}
    String sshAddress(){return server()&&paired()&&!switching ? get("ip") : "";}
    private int port(){return prefs.getInt("port",LanWire.PORT);}
    void active(boolean yes){visible=yes;timer.removeCallbacks(tick);if(yes&&!closed)timer.post(tick);}
    void close(){closed=true;generation++;timer.removeCallbacksAndMessages(null);queue.shutdown();wakeWorker.shutdownNow();cancelFile();files.shutdownNow();queueClose();}
    private void queueClose(){LanWire current=wire;if(current!=null)current.close();}
    private void reset(){if(wire!=null)wire.close();wire=null;}
    private String get(String key){return prefs.getString(key,"");}
    static JSONObject object(String k,Object v){JSONObject j=new JSONObject();try{j.put(k,v);}catch(JSONException ignored){}return j;}
    void emit(String event,JSONObject data){host.event(event,data);}
    void state(){
        JSONObject s=object("paired",paired());
        try{s.put("online",online&&paired()).put("name",get("name")).put("sync",host.getPreferences(0).getBoolean("liveSync",false))
            .put("id",devices.active()).put("address",get("ip")).put("role",server()?"server":"pc").put("devices",devices.list()).put("features",features).put("limit",fileLimit).put("wake",!get("wakeMac").isEmpty()).put("waking",wakeUntil>SystemClock.elapsedRealtime()).put("background",host.getPreferences(0).getBoolean(ClipboardPeer.BACKGROUND,false));}catch(JSONException ignored){}
        emit("state",s);
    }
    private void err(Exception e){if(!closed)emit("error",object("message",e.getMessage()==null?"Brak odpowiedzi z PC.":e.getMessage()));}
    void pair(String raw,String hint){pair(raw,hint,"pc");}
    void pair(String raw,String hint,String role){
        String code=raw.replace("-","").replace(" ","").toUpperCase(java.util.Locale.ROOT);
        if(switching||!code.matches("[A-HJ-NP-Z2-9]{16}")||!pairing.compareAndSet(false,true)){
            emit("pairError",object("message","Sprawdź szesnaście znaków kodu z PC."));return;
        }
        int g=generation;
        queue.execute(()->{
            try{
                String expected="server".equals(role)?"server":"pc";
                String address=hint.trim();
                int port="server".equals(expected)?LanWire.SERVER_PORT:LanWire.PORT;
                if(address.contains(":")){
                    String[] parts=address.split(":",-1);
                    if(parts.length!=2||!parts[1].matches("[0-9]{1,5}"))throw new IOException("Podaj adres IPv4 lub IPv4:port.");
                    port=Integer.parseInt(parts[1]);
                    if(port<1024||port>65535)throw new IOException("Port musi być w zakresie 1024–65535.");
                    address=parts[0];
                }
                LanWire.Peer peer=LanWire.discover(code,"",address,port);
                String token=LanWire.random(32);
                JSONObject req=object("op","pair").put("code",code).put("token",token).put("device",Build.MODEL).put("role",expected);
                reset();
                try(LanWire c=new LanWire(peer.ip,peer.pin,port,1800,7000)){
                    // Retain a pending credential before sending. If the reply is lost, status recovers the pairing.
                    if(closed||g!=generation)return;
                    devices.pending.edit().putString("pendingIp",peer.ip).putString("pendingPin",peer.pin)
                        .putString("pendingToken",token).putString("role",expected).putInt("port",port)
                        .putLong("expires",System.currentTimeMillis()+90000).commit();
                    c.send(req);JSONObject result=c.reply();
                    if(closed||g!=generation)return;
                    if(!expected.equals(peerRole(result))){
                        devices.pending.edit().clear().apply();
                        throw new IOException("Odpowiedziało urządzenie innego typu. Sprawdź adres i port.");
                    }
                    commitPeer(peer.ip,peer.pin,token,result,port);
                }
            }catch(Exception e){if(!closed&&g==generation)emit("pairError",object("message",e.getMessage()));}
            finally{pairing.set(false);}
        });
    }
    private static String peerRole(JSONObject result){return result.optString("role","pc");}
    private void commitPeer(String ip,String pin,String token,JSONObject result,int port){
        String role=peerRole(result);
        generation++;wakeUntil=0;cancelFile();reset();
        String id=devices.save(ip,pin,token,result.optString("name"),role,port);
        prefs=devices.prefs(id);
        capabilities(result);
        online=true;state();emit("paired",new JSONObject());
    }

    void select(String id){
        if(!devices.contains(id)||id.equals(devices.active()))return;
        switchDevice(()->devices.select(id));
    }

    void forget(){
        String id=devices.active();
        if(id.isEmpty())return;
        switchDevice(()->devices.forget(id));
    }

    private void switchDevice(Runnable select){
        if(switching||pairing.get())return;
        switching=true;
        generation++;
        wakeUntil=0;
        cancelFile();
        online=false;
        queue.execute(()->{
            try{
                if(closed)return;
                reset();select.run();
                prefs=devices.prefs(devices.active());
                features=prefs.getInt("features",0);
                fileLimit=prefs.getLong("limit",32*1024*1024);
            }finally{
                switching=false;
                if(!closed){state();timer.post(this::poll);}
            }
        });
    }

    private void recoverPair(int g){
        SharedPreferences pending=devices.pending;
        if(!pending.contains("pendingToken"))return;
        if(System.currentTimeMillis()>pending.getLong("expires",System.currentTimeMillis()+1000)){
            pending.edit().clear().apply();
            return;
        }
        String ip=pending.getString("pendingIp",""),pin=pending.getString("pendingPin",""),token=pending.getString("pendingToken","");
        int port=pending.getInt("port",LanWire.PORT);
        try(LanWire c=new LanWire(ip,pin,port,600,1300)){
            c.send(object("op","status").put("token",token));
            JSONObject result=c.reply();
            if(!closed&&g==generation&&!switching){
                if(pending.getString("role","pc").equals(peerRole(result)))commitPeer(ip,pin,token,result,port);
                else pending.edit().clear().apply();
            }
        }catch(Exception ignored){}
    }

    private JSONObject command(JSONObject json)throws Exception{
        if(!paired())throw new IOException("Najpierw sparuj komputer.");
        if(wire==null)wire=new LanWire(get("ip"),get("pin"),port(),1800,7000);
        wire.send(json.put("token",get("token")));return wire.reply();
    }
    private void poll(){
        if(closed||switching||host.locked()||wakeUntil>SystemClock.elapsedRealtime()||(!paired()&&!devices.pending.contains("pendingToken"))||!polling.compareAndSet(false,true))return;
        int g=generation;
        queue.execute(()->{
            try{
                if(closed||switching||g!=generation)return;
                recoverPair(g);
                if(!paired()||g!=generation)return;
                try{applyStatus(command(object("op","status")));}
                catch(Exception first){
                    reset();
                    LanWire.Peer peer=LanWire.discover("",get("pin"),get("ip"),port());
                    if(closed||g!=generation)return;
                    prefs.edit().putString("ip",peer.ip).apply();applyStatus(command(object("op","status")));
                }
                if(g==generation)online=true;
            }catch(Exception e){if(g==generation)online=false;reset();}
            finally{polling.set(false);if(closed)reset();else if(g==generation)state();}
        });
    }
    private void applyStatus(JSONObject result)throws IOException{
        if(!peerRole(result).equals(server()?"server":"pc"))
            throw new IOException("Odpowiedziało urządzenie innego typu.");
        capabilities(result);
    }
    private void capabilities(JSONObject result){
        features=result.optInt("features");
        fileLimit=Math.min(LanWire.MAX_FILE,result.optLong("limit",32*1024*1024));
        prefs.edit().putInt("features",features).putLong("limit",fileLimit).apply();
        JSONObject target=result.optJSONObject("wake");
        if(target!=null){
            String mac=target.optString("mac"), address=target.optString("broadcast");
            if(mac.matches("(?i)[0-9a-f]{2}(:[0-9a-f]{2}){5}")&&address.matches("[0-9.]{7,15}"))
                prefs.edit().putString("wakeMac",mac).putString("wakeBroadcast",address).apply();
        }
    }

    void wake(){
        String mac=get("wakeMac"), broadcast=get("wakeBroadcast");
        if(!paired()||server()||mac.isEmpty()){
            emit("error",object("message","Podłącz PC przez Ethernet i skonfiguruj Wake-on-LAN w aplikacji na Fedorze."));
            return;
        }
        long now=SystemClock.elapsedRealtime();
        if(wakeUntil>now)return;
        wakeUntil=now+35000;
        int g=generation;
        state();
        wakeWorker.execute(()->{
            if(closed||g!=generation)return;
            try(DatagramSocket udp=new DatagramSocket()){
                byte[] packet=new byte[102];Arrays.fill(packet,0,6,(byte)255);
                String[] parts=mac.split(":");
                for(int i=6;i<packet.length;i++)packet[i]=(byte)Integer.parseInt(parts[(i-6)%6],16);
                Set<InetAddress> destinations=new LinkedHashSet<>();
                InetAddress known=InetAddress.getByName(broadcast);
                if(LanWire.local(known))destinations.add(known);
                destinations.add(InetAddress.getByName("255.255.255.255"));
                udp.setBroadcast(true);
                boolean sent=false;
                for(int attempt=0;attempt<3;attempt++){
                    if(closed||g!=generation)return;
                    for(InetAddress address:destinations){
                        try{udp.send(new DatagramPacket(packet,packet.length,address,9));sent=true;}catch(IOException ignored){}
                    }
                    if(attempt<2)Thread.sleep(150);
                }
                if(!sent)throw new IOException("Nie udało się wysłać pakietu Wake-on-LAN.");
                emit("wakeSent",new JSONObject());
                wakeCheck(g,0);
            }catch(Exception e){
                if(!closed&&g==generation){wakeUntil=0;state();err(e);}
            }
        });
    }

    private void wakeCheck(int g,int attempt){
        if(closed||g!=generation)return;
        if(SystemClock.elapsedRealtime()>=wakeUntil){wakeUntil=0;state();return;}
        try{
            SharedPreferences target=prefs;
            String ip=target.getString("ip",""),pin=target.getString("pin",""),token=target.getString("token","");
            int port=target.getInt("port",LanWire.PORT);
            if(attempt>0&&attempt%5==0)ip=LanWire.discover("",pin,ip,port).ip;
            if(closed||g!=generation)return;
            try(LanWire probe=new LanWire(ip,pin,port,450,1000)){
                probe.send(object("op","status").put("token",token));
                JSONObject result=probe.reply();
                if(closed||g!=generation)return;
                String newIp=ip;
                queue.execute(()->{
                    if(closed||g!=generation)return;
                    reset();
                    prefs.edit().putString("ip",newIp).apply();
                    capabilities(result);
                    online=true;wakeUntil=0;state();
                });
            }
        }catch(Exception ignored){
            if(!closed)wakeWorker.schedule(()->wakeCheck(g,attempt+1),650,TimeUnit.MILLISECONDS);
        }
    }

    void syncClipboard(String local,String previous){
        if(server()||!usable()||!syncBusy.compareAndSet(false,true))return;
        int g=generation;
        queue.execute(()->{
            try{
                if(closed||g!=generation||!visible||host.locked())return;
                if(local!=null&&!local.equals(previous)){
                    command(object("op","clipSet").put("text",local));
                    if(g==generation)host.clipboardSent(local);
                }else{
                    JSONObject result=command(object("op","clipWatch").put("previous",JSONObject.wrap(previous)));
                    if(g==generation&&result.has("text"))host.applySyncedClipboard(local,result.getString("text"));
                }
            }catch(Exception e){reset();}
            finally{syncBusy.set(false);}
        });
    }

    void action(String op,String payload){
        if(op.startsWith("server")&&!server())return;
        if(server()&&!op.startsWith("server")&&!"deviceInfo".equals(op))return;
        if(!usable()){emit("error",object("message","Komputer jest offline."));return;}
        boolean motion="move".equals(op);
        if(motion&&!moving.compareAndSet(false,true))return;
        int g=generation;
        queue.execute(()->{
            JSONObject args=null;
            try{
                if(closed||g!=generation||!visible||host.locked())return;
                args=new JSONObject(payload);
                JSONObject result=command(args.put("op",op));
                if(g!=generation||closed)return;
                if("clipGet".equals(op)||("clipWatch".equals(op)&&result.has("text")))host.setClipboard(result.optString("text"));
                if("clipWatch".equals(op))return;
                if(!motion)emit(op,result.put("deviceId",devices.active()));
            }catch(Exception e){reset();if(g!=generation||closed||"clipWatch".equals(op))return;
                if(("serverFolders".equals(op)||"serverServices".equals(op))&&args!=null){
                    JSONObject failure=object("op",op);
                    try{failure.put("message",e.getMessage()).put("deviceId",devices.active())
                               .put("path",args.optString("path")).put("page",args.optInt("page"));}catch(JSONException ignored){}
                    emit("serverError",failure);
                }else if(!motion)err(e);else host.motionError(e.getMessage());}
            finally{if(motion)moving.set(false);}
        });
    }
    void cancelFile(){
        cancelled=true;
        LanWire current=fileWire;
        if(current!=null)current.close();
    }

    private long contentSize(Uri uri){
        try(Cursor rows=host.getContentResolver().query(uri,new String[]{OpenableColumns.SIZE},null,null,null)){
            if(rows!=null&&rows.moveToFirst()&&!rows.isNull(0))return rows.getLong(0);
        }catch(RuntimeException ignored){}
        return -1;
    }

    private void cleanNew(Uri uri,boolean created){
        if(created)try{android.provider.DocumentsContract.deleteDocument(host.getContentResolver(),uri);}catch(Exception ignored){}
    }

    void file(Uri uri,String name,boolean upload,boolean created){
        if(server()||!usable()||!transfer.compareAndSet(false,true)){
            cleanNew(uri,created);
            emit("error",object("message","Brak połączenia lub trwa inny transfer."));
            return;
        }
        cancelled=false;
        int g=generation;
        String deviceId=devices.active();
        SharedPreferences target=prefs;
        int targetPort=target.getInt("port",LanWire.PORT);
        boolean streaming=features>=3;
        long limit=fileLimit;
        String targetToken=target.getString("token",""), targetIp=target.getString("ip",""), targetPin=target.getString("pin","");
        fileEvent("fileStart",deviceId,object("name",name));
        files.execute(()->{
            boolean complete=false;
            try{
                if(closed||g!=generation||host.locked()||cancelled)return;
                try(LanWire connection=new LanWire(targetIp,targetPin,targetPort,1800,7000)){
                    fileWire=connection;
                    connection.socket.setSoTimeout(45000);
                    if(cancelled||g!=generation)return;
                    JSONObject request=object("op",upload?(streaming?"putStream":"put"):"get").put("token",targetToken).put("name",name);
                    if(upload){
                        long size=contentSize(uri);
                        if(size>limit)throw new IOException("Plik przekracza limit tego komputera.");
                        if(!streaming&&size<0)throw new IOException("Zaktualizuj aplikację PC, aby przesłać plik o nieznanym rozmiarze.");
                        if(!streaming)request.put("size",size);
                        connection.send(request);
                        try(InputStream input=host.getContentResolver().openInputStream(uri)){
                            if(input==null)throw new IOException("Brak dostępu do pliku.");
                            if(streaming)uploadStream(connection,input,size,limit,progress(size,deviceId));
                            else LanWire.copy(input,connection.out,size,progress(size,deviceId));
                        }
                        fileEvent("fileDone",deviceId,object("name",connection.reply().getString("name")).put("dir","send"));
                    }else{
                        connection.send(request);
                        long size=connection.reply().getLong("size");
                        if(size<0||size>LanWire.MAX_FILE)throw new IOException("Plik przekracza maksymalny rozmiar 5 GB.");
                        try(OutputStream output=host.getContentResolver().openOutputStream(uri,"wt")){
                            if(output==null)throw new IOException("Nie można zapisać pliku.");
                            LanWire.copy(connection.in,output,size,progress(size,deviceId));
                        }
                        fileEvent("fileDone",deviceId,object("name",name).put("dir","receive"));
                    }
                    complete=true;
                }
            }catch(Exception e){
                if(!cancelled&&g==generation)fileEvent("error",deviceId,object("message",e.getMessage()));
            }finally{
                fileWire=null;
                if(!complete)cleanNew(uri,created);
                fileEvent("fileEnd",deviceId,object("cancelled",cancelled));
                transfer.set(false);
            }
        });
    }

    private void fileEvent(String event,String deviceId,JSONObject data){
        try{emit(event,data.put("deviceId",deviceId));}catch(JSONException ignored){}
    }

    private LanWire.Progress progress(long total,String deviceId){
        return new LanWire.Progress(){
            private long last;
            public void update(long bytes){
                long now=SystemClock.elapsedRealtime();
                if(now-last<400)return;
                last=now;
                try{fileEvent("fileProgress",deviceId,object("bytes",bytes).put("total",total));}catch(JSONException ignored){}
            }
        };
    }

    private void uploadStream(LanWire channel,InputStream input,long size,long limit,LanWire.Progress report)throws IOException{
        byte[] buffer=new byte[65536];
        long transferred=0;
        for(int count;(count=input.read(buffer))!=-1;){
            if(cancelled)throw new InterruptedIOException();
            if(count==0)continue;
            transferred+=count;
            if(transferred>limit)throw new IOException("Plik przekracza maksymalny rozmiar 5 GB.");
            channel.out.writeInt(count);
            channel.out.write(buffer,0,count);
            report.update(transferred);
        }
        if(size>=0&&transferred!=size)throw new IOException("Rozmiar pliku zmienił się podczas odczytu.");
        channel.out.writeInt(0);
        channel.out.flush();
    }
}
