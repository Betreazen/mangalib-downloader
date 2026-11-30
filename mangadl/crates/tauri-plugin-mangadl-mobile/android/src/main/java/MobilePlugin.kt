// Kotlin-часть мобильного плагина MangaDL (спека S5 § 3).
package dev.mangadl.mobile

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.credentials.CredentialManager
import androidx.credentials.CredentialManagerCallback
import androidx.credentials.CustomCredential
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetCredentialResponse
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialException
import androidx.credentials.exceptions.NoCredentialException
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class OpenUrlArgs {
    lateinit var url: String
}

@InvokeArg
class SessionArgs {
    lateinit var key: String
    var value: String? = null
}

@InvokeArg
class ServiceArgs {
    var title: String? = null
    var text: String? = null
    var progress: Int = -1
}

@InvokeArg
class NotifyArgs {
    var title: String? = null
    var text: String? = null
    var route: String? = null
}

@InvokeArg
class SignInArgs {
    lateinit var serverClientId: String
    var nonce: String? = null
}

private const val KEY_ALIAS = "mangadl-session"
private const val PREFS = "mangadl.session"
private const val GCM_IV = 12

// POST_NOTIFICATIONS (Android 13+) — алиас для встроенных команд Tauri
// checkPermissions/requestPermissions: спрашиваем при первой скачке (спека § 7).
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications")])
class MobilePlugin(private val activity: Activity) : Plugin(activity) {
    /** Маршрут из нажатого уведомления — ждёт, пока Rust заберёт (takeRoute). */
    @Volatile
    private var pendingRoute: String? = null

    /** Холодный старт по нажатию: маршрут в интенте запуска. */
    override fun load(webView: android.webkit.WebView) {
        rememberRoute(activity.intent)
    }

    /** Приложение уже живо: нажатие приходит новым интентом. */
    override fun onNewIntent(intent: Intent) {
        rememberRoute(intent)
    }

    private fun rememberRoute(intent: Intent?) {
        val route = intent?.getStringExtra(DownloadService.EXTRA_ROUTE) ?: return
        pendingRoute = route
        intent.removeExtra(DownloadService.EXTRA_ROUTE) // поворот экрана не повторит переход
    }

    /** → { route: String? } и очистка. */
    @Command
    fun takeRoute(invoke: Invoke) {
        val ret = JSObject()
        ret.put("route", pendingRoute)
        pendingRoute = null
        invoke.resolve(ret)
    }

    /** Системные отступы в dp (= CSS-пикселях WebView): бары + вырез. */
    @Command
    fun insets(invoke: Invoke) {
        val raw = ViewCompat.getRootWindowInsets(activity.window.decorView)
            ?.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val d = activity.resources.displayMetrics.density
        val ret = JSObject()
        ret.put("top", (raw?.top ?: 0) / d)
        ret.put("bottom", (raw?.bottom ?: 0) / d)
        ret.put("left", (raw?.left ?: 0) / d)
        ret.put("right", (raw?.right ?: 0) / d)
        invoke.resolve(ret)
    }

    /** Ссылка во внешнем браузере (обновление APK, «что храним»). */
    @Command
    fun openUrl(invoke: Invoke) {
        val args = invoke.parseArgs(OpenUrlArgs::class.java)
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(args.url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity.startActivity(intent)
        invoke.resolve()
    }

    // ---- Сессия сервера (спека § 4.2): AES-GCM ключом из Android Keystore. ----
    // Ключ неэкспортируемый; шифртекст (iv ‖ ct) — в приватных SharedPreferences.

    private fun secretKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return gen.generateKey()
    }

    private fun prefs() = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    @Command
    fun sessionSet(invoke: Invoke) {
        val args = invoke.parseArgs(SessionArgs::class.java)
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, secretKey())
            val blob = cipher.iv + cipher.doFinal((args.value ?: "").toByteArray(Charsets.UTF_8))
            // commit, не apply: сессия должна лечь на диск до ответа.
            if (!prefs().edit().putString(args.key, Base64.encodeToString(blob, Base64.NO_WRAP)).commit()) {
                return invoke.reject("сессия не записалась")
            }
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("Keystore: ${e.message}")
        }
    }

    @Command
    fun sessionGet(invoke: Invoke) {
        val args = invoke.parseArgs(SessionArgs::class.java)
        val ret = JSObject()
        val stored = prefs().getString(args.key, null)
        if (stored == null) {
            ret.put("value", null)
            return invoke.resolve(ret)
        }
        try {
            val blob = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(128, blob, 0, GCM_IV))
            ret.put("value", String(cipher.doFinal(blob, GCM_IV, blob.size - GCM_IV), Charsets.UTF_8))
            invoke.resolve(ret)
        } catch (e: Exception) {
            // Ключ пересоздан (сброс блокировки экрана и т.п.) — сессии больше нет, нужен вход.
            prefs().edit().remove(args.key).commit()
            ret.put("value", null)
            invoke.resolve(ret)
        }
    }

    @Command
    fun sessionClear(invoke: Invoke) {
        val args = invoke.parseArgs(SessionArgs::class.java)
        prefs().edit().remove(args.key).commit()
        invoke.resolve()
    }

    // ---- Вход через Google (спека § 4.1): Credential Manager, кнопка «Sign in with Google». ----

    @Command
    fun googleSignIn(invoke: Invoke) {
        val args = invoke.parseArgs(SignInArgs::class.java)
        val option = GetSignInWithGoogleOption.Builder(args.serverClientId)
            .apply { args.nonce?.let { setNonce(it) } }
            .build()
        val request = GetCredentialRequest.Builder().addCredentialOption(option).build()
        CredentialManager.create(activity).getCredentialAsync(
            activity,
            request,
            null,
            ContextCompat.getMainExecutor(activity),
            object : CredentialManagerCallback<GetCredentialResponse, GetCredentialException> {
                override fun onResult(result: GetCredentialResponse) {
                    val cred = result.credential
                    if (cred is CustomCredential && cred.type == GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL) {
                        val ret = JSObject()
                        ret.put("idToken", GoogleIdTokenCredential.createFrom(cred.data).idToken)
                        invoke.resolve(ret)
                    } else {
                        invoke.reject("неожиданный тип учётных данных: ${cred.type}", "unexpected")
                    }
                }

                override fun onError(e: GetCredentialException) {
                    when (e) {
                        is GetCredentialCancellationException -> invoke.reject("вход отменён", "cancelled")
                        is NoCredentialException -> invoke.reject("нет аккаунта Google на устройстве", "no_credential")
                        else -> invoke.reject("${e.type}: ${e.message}", "failed")
                    }
                }
            },
        )
    }

    // ---- Foreground-service скачки (спека § 7): см. DownloadService. ----

    @Command
    fun downloadServiceStart(invoke: Invoke) {
        val a = invoke.parseArgs(ServiceArgs::class.java)
        // Всегда отвечаем: Rust не должен ждать ответа, которого не будет.
        runCatching { DownloadService.send(activity, DownloadService.ACTION_START, a.title, a.text, a.progress) }
            .onSuccess { invoke.resolve() }
            .onFailure { invoke.reject("сервис скачки: ${it.message}") }
    }

    @Command
    fun downloadServiceUpdate(invoke: Invoke) {
        val a = invoke.parseArgs(ServiceArgs::class.java)
        // Всегда отвечаем: Rust не должен ждать ответа, которого не будет.
        runCatching { DownloadService.send(activity, DownloadService.ACTION_UPDATE, a.title, a.text, a.progress) }
            .onSuccess { invoke.resolve() }
            .onFailure { invoke.reject("сервис скачки: ${it.message}") }
    }

    /** `text` непустой — итоговое уведомление («Скачано 42 гл.»). */
    @Command
    fun downloadServiceStop(invoke: Invoke) {
        val a = invoke.parseArgs(ServiceArgs::class.java)
        runCatching { DownloadService.send(activity, DownloadService.ACTION_STOP, a.title, a.text, -1) }
            .onSuccess { invoke.resolve() }
            .onFailure { invoke.reject("сервис скачки: ${it.message}") }
    }

    @Command
    fun downloadServiceState(invoke: Invoke) {
        val ret = JSObject()
        ret.put("running", DownloadService.running)
        invoke.resolve(ret)
    }

    /** Уведомление-событие: title + text (спека § 7, notify.rs S4 на ПК). */
    @Command
    fun notify(invoke: Invoke) {
        val a = invoke.parseArgs(NotifyArgs::class.java)
        runCatching { DownloadService.postEvent(activity, a.title ?: "MangaDL", a.text ?: "", a.route) }
            .onSuccess { invoke.resolve() }
            .onFailure { invoke.reject("уведомление: ${it.message}") }
    }

    // ---- Общая папка (спека § 8): «Доступ ко всем файлам». ----

    /** Есть ли доступ ко всем файлам и где общая папка MangaDL. */
    @Command
    fun storageStatus(invoke: Invoke) {
        val ret = JSObject()
        val granted = Build.VERSION.SDK_INT < Build.VERSION_CODES.R || Environment.isExternalStorageManager()
        ret.put("allFiles", granted)
        ret.put("sharedDir", java.io.File(Environment.getExternalStorageDirectory(), "MangaDL").absolutePath)
        invoke.resolve(ret)
    }

    /** Открыть системный экран разрешения (результат — повторным storageStatus). */
    @Command
    fun storageRequestAllFiles(invoke: Invoke) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:" + activity.packageName))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
        }
        invoke.resolve()
    }
}
