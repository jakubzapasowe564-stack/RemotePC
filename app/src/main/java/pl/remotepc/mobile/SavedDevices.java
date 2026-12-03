package pl.remotepc.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** Keeps trusted identities private and migrates a single desktop pairing on first use. */
final class SavedDevices {
    private static final Object LOCK=new Object();
    final SharedPreferences catalog;
    final SharedPreferences pending;
    private final Context context;

    SavedDevices(Context context){
        this.context=context.getApplicationContext();
        catalog=this.context.getSharedPreferences("device-list",Context.MODE_PRIVATE);
        pending=this.context.getSharedPreferences("device-pending",Context.MODE_PRIVATE);
        synchronized(LOCK){
            if(catalog.getBoolean("migrated",false))return;
            SharedPreferences old=this.context.getSharedPreferences("trusted-pc",Context.MODE_PRIVATE);
            if(old.contains("token")){
                SharedPreferences.Editor target=prefs("legacy").edit().putString("role","pc");
                for(String key:new String[]{"ip","pin","token","name","wakeMac","wakeBroadcast"}){
                    if(old.contains(key))target.putString(key,old.getString(key,""));
                }
                target.commit();
                catalog.edit().putString("ids",new JSONArray().put("legacy").toString())
                    .putString("active","legacy").putString("desktop","legacy").putBoolean("migrated",true).commit();
            }else{
                if(old.contains("pendingToken")){
                    SharedPreferences.Editor request=pending.edit().putInt("port",LanWire.PORT).putString("role","pc");
                    for(String key:new String[]{"pendingIp","pendingPin","pendingToken"})
                        request.putString(key,old.getString(key,""));
                    request.commit();
                }
                catalog.edit().putBoolean("migrated",true).commit();
            }
            old.edit().clear().apply();
        }
    }

    String active(){return catalog.getString("active","");}
    SharedPreferences desktop(){return prefs(catalog.getString("desktop",""));}
    SharedPreferences prefs(String id){return context.getSharedPreferences("trusted-device-"+id,Context.MODE_PRIVATE);}

    List<String> ids(){
        List<String> ids=new ArrayList<>();
        try{
            JSONArray a=new JSONArray(catalog.getString("ids","[]"));
            for(int i=0;i<a.length();i++)ids.add(a.getString(i));
        }catch(Exception ignored){}
        return ids;
    }

    boolean contains(String id){return ids().contains(id);}
    String byPin(String pin){
        for(String id:ids())if(pin.equals(prefs(id).getString("pin","")))return id;
        return "";
    }

    String save(String ip,String pin,String token,String name,String role,int port){
        synchronized(LOCK){
            List<String> ids=ids();
            String id=byPin(pin);
            if(id.isEmpty()){
                id=LanWire.random(8);
                ids.add(id);
            }
            prefs(id).edit().putString("ip",ip).putString("pin",pin).putString("token",token)
                .putString("name",name).putString("role",role).putInt("port",port).commit();
            SharedPreferences.Editor edit=catalog.edit().putString("ids",new JSONArray(ids).toString()).putString("active",id);
            if(role.equals("pc"))edit.putString("desktop",id);
            edit.commit();
            pending.edit().clear().apply();
            return id;
        }
    }

    void select(String id){
        synchronized(LOCK){
            if(!contains(id))return;
            SharedPreferences.Editor edit=catalog.edit().putString("active",id);
            if("pc".equals(prefs(id).getString("role","pc")))edit.putString("desktop",id);
            edit.commit();
        }
    }

    void forget(String id){
        synchronized(LOCK){
            List<String> ids=ids();
            if(!ids.remove(id))return;
            SharedPreferences.Editor edit=catalog.edit().putString("ids",new JSONArray(ids).toString());
            String fallback="";
            for(String other:ids)if("pc".equals(prefs(other).getString("role","pc"))){fallback=other;break;}
            if(id.equals(catalog.getString("desktop","")))edit.putString("desktop",fallback);
            if(id.equals(active()))edit.putString("active",ids.isEmpty()?"":ids.get(0));
            edit.commit();
            prefs(id).edit().clear().apply();
        }
    }

    JSONArray list(){
        JSONArray result=new JSONArray();
        for(String id:ids()){
            SharedPreferences entry=prefs(id);
            try{
                result.put(new JSONObject().put("id",id).put("name",entry.getString("name",""))
                    .put("ip",entry.getString("ip","")).put("port",entry.getInt("port",LanWire.PORT))
                    .put("role",entry.getString("role","pc")));
            }catch(Exception ignored){}
        }
        return result;
    }
}
