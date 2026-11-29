// Kotlin-часть мобильного плагина MangaDL (спека S5 § 3).
package dev.mangadl.mobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class OpenUrlArgs {
    lateinit var url: String
}

@TauriPlugin
class MobilePlugin(private val activity: Activity) : Plugin(activity) {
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
}
