package com.solara.plural.qa2;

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

/**
 * Minimal secure storage bridge for the Rust session cookie and the
 * offline snapshot cache.
 *
 * Plaintext never touches disk: AES-256 keys live in the Android
 * Keystore (hardware-backed where available) and only Base64
 * ciphertext+IV is stored in private SharedPreferences. Session and
 * cache use separate prefs files and keystore aliases, so clearing one
 * never disturbs the other. No androidx dependency, no secrets in source.
 */
public final class SecureStore {

    private static final String KEY_ALIAS = "solara_qa2_session_v1";
    private static final String PREFS = "solara_qa2_secure";
    private static final String ENTRY = "session_cookie_v1";

    private static final String CACHE_KEY_ALIAS = "solara_qa2_cache_v1";
    private static final String CACHE_PREFS = "solara_qa2_cache";
    private static final String CACHE_ENTRY = "snapshot_v1";

    private static final int GCM_TAG_BITS = 128;

    private SecureStore() {
    }

    public static boolean save(Context context, String value) {
        return saveEntry(context, PREFS, ENTRY, KEY_ALIAS, value);
    }

    public static String load(Context context) {
        return loadEntry(context, PREFS, ENTRY, KEY_ALIAS);
    }

    public static boolean clear(Context context) {
        return clearEntry(context, PREFS, ENTRY);
    }

    /** Offline snapshot (JSON owned by Rust; never credentials). */
    public static boolean saveCache(Context context, String value) {
        return saveEntry(context, CACHE_PREFS, CACHE_ENTRY, CACHE_KEY_ALIAS, value);
    }

    public static String loadCache(Context context) {
        return loadEntry(context, CACHE_PREFS, CACHE_ENTRY, CACHE_KEY_ALIAS);
    }

    public static boolean clearCache(Context context) {
        return clearEntry(context, CACHE_PREFS, CACHE_ENTRY);
    }

    private static boolean saveEntry(Context context, String prefsName, String entry,
                                     String alias, String value) {
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey(alias));
            byte[] iv = cipher.getIV();
            byte[] encrypted = cipher.doFinal(value.getBytes(StandardCharsets.UTF_8));
            String stored = Base64.encodeToString(iv, Base64.NO_WRAP)
                    + ":" + Base64.encodeToString(encrypted, Base64.NO_WRAP);
            // Synchronous commit: Rust must not believe the value is
            // persisted when the write actually failed.
            return prefs(context, prefsName).edit().putString(entry, stored).commit();
        } catch (Exception ignored) {
            // Rust treats a missing stored value as "nothing saved".
            return false;
        }
    }

    private static String loadEntry(Context context, String prefsName, String entry,
                                    String alias) {
        try {
            String stored = prefs(context, prefsName).getString(entry, null);
            if (stored == null) {
                return null;
            }
            String[] parts = stored.split(":", 2);
            if (parts.length != 2) {
                return null;
            }
            byte[] iv = Base64.decode(parts[0], Base64.NO_WRAP);
            byte[] encrypted = Base64.decode(parts[1], Base64.NO_WRAP);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(alias),
                    new GCMParameterSpec(GCM_TAG_BITS, iv));
            byte[] plain = cipher.doFinal(encrypted);
            return new String(plain, StandardCharsets.UTF_8);
        } catch (Exception ignored) {
            return null;
        }
    }

    private static boolean clearEntry(Context context, String prefsName, String entry) {
        // Synchronous commit: callers must know whether the entry is gone.
        return prefs(context, prefsName).edit().remove(entry).commit();
    }

    private static SharedPreferences prefs(Context context, String prefsName) {
        return context.getApplicationContext()
                .getSharedPreferences(prefsName, Context.MODE_PRIVATE);
    }

    private static SecretKey getOrCreateKey(String alias) throws Exception {
        KeyStore keyStore = KeyStore.getInstance("AndroidKeyStore");
        keyStore.load(null);
        if (keyStore.containsAlias(alias)) {
            return ((KeyStore.SecretKeyEntry) keyStore.getEntry(alias, null)).getSecretKey();
        }
        KeyGenerator generator = KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return generator.generateKey();
    }
}
