package wd.monitor;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.security.KeyStore;
import java.nio.charset.StandardCharsets;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

final class Enrollment {
    record Values(String endpoint, String pin, String token) {}
    static long validFrom(Context c){return prefs(c).getLong("validFrom",Long.MAX_VALUE);}
    private static final String KEY="wd.monitor.big-client-token.v1";
    private static SharedPreferences prefs(Context c){return c.getSharedPreferences("big-private-enrollment",Context.MODE_PRIVATE);}
    private static SecretKey key()throws Exception{
        KeyStore ks=KeyStore.getInstance("AndroidKeyStore");ks.load(null);
        java.security.Key existing=ks.getKey(KEY,null);
        if(existing instanceof SecretKey)return (SecretKey)existing;
        KeyGenerator generator=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(KEY,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
        return generator.generateKey();
    }
    static void save(Context c,Values v)throws Exception{
        if(v.endpoint().isEmpty()){prefs(c).edit().clear().apply();return;}
        new PrivateGateway(v.endpoint(),v.pin(),v.token()); // validate locally; no connection is made
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");cipher.init(Cipher.ENCRYPT_MODE,key());
        byte[] secret=cipher.doFinal(v.token().getBytes(StandardCharsets.US_ASCII));
        prefs(c).edit().putLong("validFrom",prefs(c).getLong("validFrom",System.currentTimeMillis())).putString("endpoint",v.endpoint()).putString("pin",v.pin())
            .putString("iv",Base64.encodeToString(cipher.getIV(),Base64.NO_WRAP))
            .putString("encrypted",Base64.encodeToString(secret,Base64.NO_WRAP)).apply();
    }
    static Values load(Context c){
        SharedPreferences p=prefs(c);String endpoint=p.getString("endpoint","");
        if(endpoint.isEmpty())return new Values("","","");
        try{
            byte[] iv=Base64.decode(p.getString("iv",""),Base64.DEFAULT);
            Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE,key(),new GCMParameterSpec(128,iv));
            byte[] raw=cipher.doFinal(Base64.decode(p.getString("encrypted",""),Base64.DEFAULT));
            return new Values(endpoint,p.getString("pin",""),new String(raw,StandardCharsets.US_ASCII));
        }catch(Exception unreadable){return new Values(endpoint,p.getString("pin",""),"");}
    }
}