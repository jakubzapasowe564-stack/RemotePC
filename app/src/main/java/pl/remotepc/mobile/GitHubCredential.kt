package pl.remotepc.mobile

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.IOException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class GitHubCredential(context: Context) {
    private val prefs = context.getSharedPreferences(ALIAS, Context.MODE_PRIVATE)

    private fun key(create: Boolean): SecretKey? {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val existing = store.getKey(ALIAS, null) as SecretKey?
        if (existing != null || !create) return existing
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val spec = KeyGenParameterSpec.Builder(ALIAS, purposes)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply { init(spec) }
            .generateKey()
    }

    @Synchronized
    fun read(): String {
        val data = prefs.getString("token", "").orEmpty()
        if (data.isEmpty()) return ""
        return try {
            val secret = key(false) ?: return ""
            val iv = Base64.decode(prefs.getString("iv", "").orEmpty(), Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(128, iv))
            cipher.doFinal(Base64.decode(data, Base64.NO_WRAP)).toString(Charsets.US_ASCII)
        } catch (_: Exception) {
            ""
        }
    }

    @Synchronized
    @Throws(Exception::class)
    fun save(value: String) {
        val editor = prefs.edit()
        if (value.isEmpty()) {
            editor.clear()
        } else {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key(true))
            val encrypted = cipher.doFinal(value.toByteArray(Charsets.US_ASCII))
            editor.putString("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
            editor.putString("token", Base64.encodeToString(encrypted, Base64.NO_WRAP))
        }
        if (!editor.commit()) throw IOException("Nie udało się zapisać ustawień aktualizacji.")
    }

    private companion object {
        const val ALIAS = "remotepc-github"
    }
}
