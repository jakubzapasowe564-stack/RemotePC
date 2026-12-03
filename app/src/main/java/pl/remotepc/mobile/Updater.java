package pl.remotepc.mobile;

import android.content.SharedPreferences;
import android.content.pm.*;
import android.os.Build;
import org.json.*;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;

final class Updater {
    private static final String MANIFEST="remotepc-release.json";
    private static final Set<String> DOWNLOAD_HOSTS=new HashSet<>(Arrays.asList(
        "release-assets.githubusercontent.com","objects.githubusercontent.com"));
    private static final int MAX_BYTES=100*1024*1024;
    private final MainActivity host;
    private final SharedPreferences prefs;
    private final GitHubCredential credential;
    private final long installed;
    private final ExecutorService io=Executors.newSingleThreadExecutor();
    private final AtomicBoolean checking=new AtomicBoolean();
    private volatile boolean closed;

    Updater(MainActivity host){
        this.host=host;
        prefs=host.getSharedPreferences("release",0);
        credential=new GitHubCredential(host);
        try{installed=code(host.getPackageManager().getPackageInfo(host.getPackageName(),0));}
        catch(PackageManager.NameNotFoundException e){throw new IllegalStateException(e);}
        if(!required())prefs.edit().clear().apply();
    }
    boolean required(){return prefs.getLong("code",0)>installed;}
    String versionLabel(){return prefs.getString("name",Long.toString(prefs.getLong("code",0)));}
    static long code(PackageInfo p){return Build.VERSION.SDK_INT>=28?p.getLongVersionCode():p.versionCode;}
    void close(){closed=true;io.shutdownNow();}
    private void post(Runnable r){if(!closed)host.runOnUiThread(()->{if(!closed&&!host.isDestroyed())r.run();});}
    private HttpURLConnection connect(String path,boolean metadata,String token)throws IOException{
        URL url=new URL(ReleaseConfig.BASE+path);
        for(int hops=0;hops<6;hops++){
            String domain=url.getHost().toLowerCase(Locale.ROOT);
            if(!"https".equals(url.getProtocol())||url.getUserInfo()!=null||
                (url.getPort()!=-1&&url.getPort()!=443)||(hops>0&&!DOWNLOAD_HOSTS.contains(domain)))
                throw new IOException("Adres poza kanałem aktualizacji GitHub.");
            HttpURLConnection c=(HttpURLConnection)url.openConnection();
            c.setConnectTimeout(metadata?3500:7000);c.setReadTimeout(metadata?4500:18000);
            c.setUseCaches(false);c.setInstanceFollowRedirects(false);
            c.setRequestProperty("Cache-Control","no-cache");
            if(hops==0){
                c.setRequestProperty("Authorization","Bearer "+token);
                c.setRequestProperty("Accept",metadata?"application/vnd.github+json":"application/octet-stream");
            }
            try{
                int status=c.getResponseCode();
                if(status==200)return c;
                String next=c.getHeaderField("Location");
                if((status!=301&&status!=302&&status!=303&&status!=307&&status!=308)||next==null)
                    throw new IOException("HTTP "+status);
                url=new URL(url,next);
            }catch(IOException e){c.disconnect();throw e;}
            c.disconnect();
        }
        throw new IOException("Zbyt wiele przekierowań GitHub.");
    }
    private JSONObject readJson(String path,boolean metadata,String token,int limit)throws IOException,JSONException{
        HttpURLConnection c=connect(path,metadata,token);
        try(InputStream in=c.getInputStream();ByteArrayOutputStream out=new ByteArrayOutputStream()){
            byte[] b=new byte[2048];
            for(int n;(n=in.read(b))!=-1;){
                if(out.size()+n>limit)throw new IOException("Odpowiedź GitHub jest za duża.");
                out.write(b,0,n);
            }
            return new JSONObject(new String(out.toByteArray(),StandardCharsets.UTF_8));
        }finally{c.disconnect();}
    }
    private static JSONObject asset(JSONObject release,String name)throws JSONException{
        JSONArray assets=release.getJSONArray("assets");
        for(int i=0;i<assets.length();i++){
            JSONObject item=assets.getJSONObject(i);
            if(name.equals(item.optString("name"))&&item.optLong("id")>0)return item;
        }
        throw new JSONException("GitHub Release nie zawiera "+name);
    }
    void setToken(String token){
        io.execute(()->{
            try{
                credential.save(token);
                post(()->host.githubAccessResult(token.isEmpty()?"Usunięto dostęp do GitHuba.":"Zapisano dostęp do GitHuba. Sprawdzam wydanie."));
                check(true);
            }catch(Exception error){post(()->host.githubAccessResult("Nie udało się zapisać dostępu do GitHuba."));}
        });
    }
    static boolean releaseMatches(String tag,String version,String file,String hash,long size){
        return version.matches("[0-9]+[.][0-9]+[.][0-9]+")&&tag.equals("v"+version)&&
            file.equals("RemotePC-"+version+".apk")&&hash.matches("[a-f0-9]{64}")&&size>0&&size<=MAX_BYTES;
    }
    void check(){check(false);}
    private void check(boolean report){
        if(closed||ReleaseConfig.BASE.isEmpty()||!checking.compareAndSet(false,true))return;
        io.execute(()->{
            try{
                String token=credential.read();
                if(token.isEmpty())return;
                JSONObject release=readJson("/releases/latest",true,token,256*1024);
                long manifest=asset(release,MANIFEST).getLong("id");
                JSONObject row=readJson("/releases/assets/"+manifest,false,token,16384);
                long next=row.getLong("version_code");
                String name=row.getString("version_name"),tag=row.getString("tag"),path=row.getString("apk_path"),hash=row.getString("sha256");
                long size=row.optLong("size_bytes",0);
                if(!releaseMatches(tag,name,path,hash,size)||!tag.equals(release.getString("tag_name")))
                    throw new JSONException("Niespójne wydanie GitHub.");
                JSONObject apk=asset(release,path);
                if(apk.getLong("size")!=size)throw new JSONException("Niezgodny rozmiar APK.");
                if(report&&next<=installed)post(()->host.githubAccessResult("Połączono z GitHubem. Masz aktualną wersję."));
                if(next<=installed)return;
                if(!closed&&next>=prefs.getLong("code",0)){
                    prefs.edit().putLong("code",next).putLong("asset",apk.getLong("id")).putString("name",name).putString("tag",tag).putString("path",path)
                        .putString("hash",hash).putLong("size",size).commit();
                }
            }catch(IOException|JSONException ignored){
                if(report)post(()->host.githubAccessResult("GitHub odrzucił dostęp lub nie ma poprawnego wydania."));
            }
            finally{checking.set(false);post(host::finishCheck);}
        });
    }
    private static String digest(File file)throws IOException,GeneralSecurityException{
        MessageDigest md=MessageDigest.getInstance("SHA-256");
        try(InputStream in=new FileInputStream(file)){byte[] b=new byte[32768];int n;while((n=in.read(b))!=-1)md.update(b,0,n);}
        StringBuilder out=new StringBuilder();for(byte b:md.digest())out.append(String.format(Locale.ROOT,"%02x",b&255));return out.toString();
    }
    private void verify(File file,long size,String hash,long next)throws Exception{
        if(file.length()!=size||!digest(file).equals(hash))throw new SecurityException();
        PackageManager pm=host.getPackageManager();
        PackageInfo archive=pm.getPackageArchiveInfo(file.getPath(),PackageManager.GET_SIGNATURES);
        PackageInfo current=pm.getPackageInfo(host.getPackageName(),PackageManager.GET_SIGNATURES);
        if(archive==null||!host.getPackageName().equals(archive.packageName)||code(archive)!=next||
           archive.signatures==null||archive.signatures.length==0||!Arrays.equals(archive.signatures,current.signatures))throw new SecurityException();
    }
    void download(){
        io.execute(()->{
            File tmp=null;
            try{
                long next=prefs.getLong("code",0),size=prefs.getLong("size",0);String path=prefs.getString("path",""),hash=prefs.getString("hash","");
                String tag=prefs.getString("tag",""),name=prefs.getString("name","");
                long asset=prefs.getLong("asset",0);
                if(asset<=0)throw new SecurityException();
                if(next<=installed||!releaseMatches(tag,name,path,hash,size))throw new SecurityException();
                File target=UpdateFile.file(host);
                if(target.isFile()&&target.length()==size&&digest(target).equals(hash)){
                    verify(target,size,hash,next);post(host::launchInstaller);return;
                }
                tmp=File.createTempFile("remotepc-", ".apk",host.getCacheDir());
                String token=credential.read();
                if(token.isEmpty()){
                    post(()->host.message("Ustaw dostęp do prywatnego repozytorium GitHub."));
                    return;
                }
                HttpURLConnection c=connect("/releases/assets/"+asset,false,token);
                try(InputStream in=c.getInputStream();FileOutputStream out=new FileOutputStream(tmp)){
                    byte[] b=new byte[32768];int n,last=-1;long total=0;
                    while((n=in.read(b))!=-1){
                        if(closed||Thread.currentThread().isInterrupted())throw new InterruptedIOException();
                        total+=n;if(total>size)throw new SecurityException();
                        out.write(b,0,n);int pct=(int)(100*total/size);if(pct!=last){last=pct;post(()->host.bytes(pct));}
                    }
                    out.getFD().sync();
                }finally{c.disconnect();}
                verify(tmp,size,hash,next);if(closed)return;
                if(!tmp.renameTo(target))throw new IOException();
                post(host::launchInstaller);
            }catch(SecurityException e){post(()->host.message("Weryfikacja pakietu nie powiodła się. Sprawdź aktualizację ponownie."));}
            catch(Exception e){post(()->host.message("Nie udało się przygotować aktualizacji. Sprawdź połączenie i spróbuj ponownie."));}
            finally{if(tmp!=null)tmp.delete();}
        });
    }
}

