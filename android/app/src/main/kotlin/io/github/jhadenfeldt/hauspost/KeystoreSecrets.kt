package io.github.jhadenfeldt.hauspost

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.hauspost.Secrets

/** Passwords, encrypted with a key that never leaves the Android Keystore. */
class KeystoreSecrets(context: Context) : Secrets {
    private val saved = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    override fun load(key: String): String? {
        val bytes = Base64.decode(saved.getString(key, null) ?: return null, Base64.NO_WRAP)
        return try {
            val cipher = Cipher.getInstance(MODE)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, IV))
            cipher.updateAAD(key.toByteArray())
            String(cipher.doFinal(bytes, IV, bytes.size - IV))
        } catch (_: GeneralSecurityException) {
            null // the Keystore lost the key, so the user has to sign in again
        }
    }

    override fun save(key: String, secret: String) {
        val cipher = Cipher.getInstance(MODE).apply { init(Cipher.ENCRYPT_MODE, key()) }
        cipher.updateAAD(key.toByteArray())
        val bytes = cipher.iv + cipher.doFinal(secret.toByteArray())
        saved.edit { putString(key, Base64.encodeToString(bytes, Base64.NO_WRAP)) }
    }

    override fun remove(key: String) = saved.edit { remove(key) }

    private companion object {
        const val ALIAS = "hauspost"
        const val MODE = "AES/GCM/NoPadding"
        const val IV = 12
    }
}
