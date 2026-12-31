package tools.scramble.ui;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.spec.GCMParameterSpec;

/** Each method takes the key's name, the preferences' name and the secret's. */
final class Secrets {
    private static final String STORE = "AndroidKeyStore";
    private static final int IV = 12;
    private static final int TAG_BITS = 128;

    private static SharedPreferences kept(Context context, String file) {
        return context.getSharedPreferences(file, Context.MODE_PRIVATE);
    }

    private static Cipher cipher() throws GeneralSecurityException {
        return Cipher.getInstance("AES/GCM/NoPadding");
    }

    private static KeyStore store() throws Exception {
        KeyStore store = KeyStore.getInstance(STORE);
        store.load(null);
        return store;
    }

    private static Key master(String alias) throws Exception {
        Key key = store().getKey(alias, null);
        if (key != null) {
            return key;
        }
        KeyGenerator maker = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
        maker.init(new KeyGenParameterSpec.Builder(
                alias, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return maker.generateKey();
    }

    static synchronized void set(Context context, String[] texts) throws Exception {
        String name = texts[2];
        String secret = texts[3];
        Cipher cipher = cipher();
        cipher.init(Cipher.ENCRYPT_MODE, master(texts[0]));
        cipher.updateAAD(name.getBytes(StandardCharsets.UTF_8));
        byte[] sealed = cipher.doFinal(secret.getBytes(StandardCharsets.UTF_8));
        byte[] iv = cipher.getIV();
        byte[] all = Arrays.copyOf(iv, iv.length + sealed.length);
        System.arraycopy(sealed, 0, all, iv.length, sealed.length);
        String text = Base64.encodeToString(all, Base64.NO_WRAP);
        if (!kept(context, texts[1]).edit().putString(name, text).commit()) {
            throw new java.io.IOException("the secret was not written");
        }
    }

    static synchronized String get(Context context, String[] texts) throws Exception {
        String name = texts[2];
        String text = kept(context, texts[1]).getString(name, null);
        if (text == null) {
            return null;
        }
        byte[] all = Base64.decode(text, Base64.NO_WRAP);
        Cipher cipher = cipher();
        cipher.init(Cipher.DECRYPT_MODE, master(texts[0]), new GCMParameterSpec(TAG_BITS, all, 0, IV));
        cipher.updateAAD(name.getBytes(StandardCharsets.UTF_8));
        return new String(cipher.doFinal(all, IV, all.length - IV), StandardCharsets.UTF_8);
    }

    static synchronized void delete(Context context, String[] texts) throws Exception {
        String name = texts[2];
        if (!kept(context, texts[1]).edit().remove(name).commit()) {
            throw new java.io.IOException("the secret was not removed");
        }
    }
}
