package pl.remotepc.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

final class GitHubCredential {
    private static final String ALIAS="remotepc-github";
    private final SharedPreferences prefs;

    GitHubCredential(Context context){prefs=context.getSharedPreferences(ALIAS,0);}

    private SecretKey key(boolean create)throws Exception{
        KeyStore store=KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        SecretKey existing=(SecretKey)store.getKey(ALIAS,null);
        if(existing!=null||!create)return existing;
        KeyGenerator generator=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
        return generator.generateKey();
    }

    synchronized String read(){
        String data=prefs.getString("token","");
        if(data.isEmpty())return "";
        try{
            SecretKey key=key(false);
            if(key==null)return "";
            byte[] iv=Base64.decode(prefs.getString("iv",""),Base64.NO_WRAP);
            Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE,key,new GCMParameterSpec(128,iv));
            return new String(cipher.doFinal(Base64.decode(data,Base64.NO_WRAP)),StandardCharsets.US_ASCII);
        }catch(Exception e){return "";}
    }

    synchronized void save(String value)throws Exception{
        if(value.isEmpty()){
            if(!prefs.edit().clear().commit())throw new java.io.IOException();
            return;
        }
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE,key(true));
        SharedPreferences.Editor edit=prefs.edit()
            .putString("iv",Base64.encodeToString(cipher.getIV(),Base64.NO_WRAP))
            .putString("token",Base64.encodeToString(cipher.doFinal(value.getBytes(StandardCharsets.US_ASCII)),Base64.NO_WRAP));
        if(!edit.commit())throw new java.io.IOException();
    }
}
