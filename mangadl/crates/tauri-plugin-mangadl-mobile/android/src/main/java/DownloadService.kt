// Foreground-service на время очереди скачки (спека S5 § 7). Скачка идёт в
// Rust в этом же процессе; сервис только не даёт системе убить процесс, пока
// приложение свёрнуто, и показывает прогресс в уведомлении.
package dev.mangadl.mobile

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

class DownloadService : Service() {
    companion object {
        const val CHANNEL = "mangadl.downloads"
        const val ONGOING_ID = 4101
        const val SUMMARY_ID = 4102
        const val ACTION_START = "dev.mangadl.mobile.START"
        const val ACTION_UPDATE = "dev.mangadl.mobile.UPDATE"
        const val ACTION_STOP = "dev.mangadl.mobile.STOP"
        const val EXTRA_TEXT = "text"
        const val EXTRA_PROGRESS = "progress" // 0..100, -1 = неизвестно

        @Volatile
        var running = false
            private set

        /** Живой экземпляр — для остановки без startService (из фона он запрещён). */
        @Volatile
        private var instance: DownloadService? = null

        /** STOP пришёл раньше, чем сервис стартовал (короткий джоб) — итог для него. */
        @Volatile
        private var pendingStop: String? = null

        fun ensureChannel(ctx: Context) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
            val nm = ctx.getSystemService(NotificationManager::class.java)
            if (nm.getNotificationChannel(CHANNEL) == null) {
                nm.createNotificationChannel(
                    NotificationChannel(CHANNEL, "Скачивание", NotificationManager.IMPORTANCE_LOW)
                )
            }
        }

        @Volatile
        private var title = "MangaDL"

        fun send(ctx: Context, action: String, title: String?, text: String?, progress: Int) {
            title?.let { this.title = it }
            if (action == ACTION_UPDATE) {
                // Не через startService: из фона Android его запрещает
                // (BackgroundServiceStartNotAllowedException) — обновляем уведомление
                // сервиса напрямую. Без разрешения POST_NOTIFICATIONS — молча.
                if (running) {
                    runCatching { NotificationManagerCompat.from(ctx).notify(ONGOING_ID, ongoing(ctx, text ?: "", progress)) }
                }
                return
            }
            if (action == ACTION_STOP) {
                val svc = instance
                if (svc != null) svc.finish(text ?: "") else pendingStop = text ?: ""
                return
            }
            pendingStop = null
            val intent = Intent(ctx, DownloadService::class.java)
                .setAction(action)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_PROGRESS, progress)
            // ponytail: старт из фона (удалённая команда при свёрнутом приложении)
            // Android 12+ может запретить — тогда скачка идёт без сервиса.
            ContextCompat.startForegroundService(ctx, intent)
        }

        const val EVENTS = "mangadl.events"
        /** Экран по клику (формат notify://open ПК: "title:<uid>", "about", "/…"). */
        const val EXTRA_ROUTE = "mangadl.route"

        /** Уведомление-событие (новые главы, обновление, удалённая команда; § 7). */
        fun postEvent(ctx: Context, title: String, text: String, route: String?) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val nm = ctx.getSystemService(NotificationManager::class.java)
                if (nm.getNotificationChannel(EVENTS) == null) {
                    nm.createNotificationChannel(
                        NotificationChannel(EVENTS, "Новые главы и обновления", NotificationManager.IMPORTANCE_DEFAULT)
                    )
                }
            }
            // Своё id на событие (не затирают друг друга) — оно же requestCode
            // PendingIntent: иначе Android склеит интенты и маршруты перепутаются.
            val id = (System.currentTimeMillis() % Int.MAX_VALUE).toInt()
            val n = NotificationCompat.Builder(ctx, EVENTS)
                .setSmallIcon(android.R.drawable.stat_notify_more)
                .setContentTitle(title)
                .setContentText(text)
                .setStyle(NotificationCompat.BigTextStyle().bigText(text))
                .setAutoCancel(true)
                .setContentIntent(openApp(ctx, route, id))
                .build()
            // Без POST_NOTIFICATIONS — молча.
            runCatching { NotificationManagerCompat.from(ctx).notify(id, n) }
        }

        private fun openApp(ctx: Context, route: String? = null, requestCode: Int = 0): PendingIntent? {
            val launch = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName) ?: return null
            route?.let { launch.putExtra(EXTRA_ROUTE, it) }
            return PendingIntent.getActivity(ctx, requestCode, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }

        fun ongoing(ctx: Context, text: String, progress: Int) =
            NotificationCompat.Builder(ctx, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(title)
                .setContentText(text)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setContentIntent(openApp(ctx))
                .setProgress(100, progress.coerceIn(0, 100), progress < 0)
                .build()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureChannel(this)
        val text = intent?.getStringExtra(EXTRA_TEXT) ?: ""
        val progress = intent?.getIntExtra(EXTRA_PROGRESS, -1) ?: -1
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        ServiceCompat.startForeground(this, ONGOING_ID, ongoing(this, text, progress), type)
        instance = this
        running = true
        pendingStop?.let { pendingStop = null; finish(it) }
        return START_NOT_STICKY // после убийства процесса докачка — при следующем открытии
    }

    /** Стоп с итоговым уведомлением (пустой текст — без итога). */
    fun finish(summary: String) {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        if (summary.isNotEmpty()) postSummary(summary)
        running = false
        instance = null
        stopSelf()
    }

    override fun onDestroy() {
        running = false
        if (instance === this) instance = null
        super.onDestroy()
    }

    private fun postSummary(text: String) {
        val n = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("MangaDL")
            .setContentText(text)
            .setAutoCancel(true)
            .setContentIntent(openApp(this))
            .build()
        runCatching { NotificationManagerCompat.from(this).notify(SUMMARY_ID, n) }
    }
}
