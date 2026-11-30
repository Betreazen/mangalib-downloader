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
        const val EXTRA_TITLE = "title"
        const val EXTRA_TEXT = "text"
        const val EXTRA_PROGRESS = "progress" // 0..100, -1 = неизвестно

        @Volatile
        var running = false
            private set

        fun ensureChannel(ctx: Context) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
            val nm = ctx.getSystemService(NotificationManager::class.java)
            if (nm.getNotificationChannel(CHANNEL) == null) {
                nm.createNotificationChannel(
                    NotificationChannel(CHANNEL, "Скачивание", NotificationManager.IMPORTANCE_LOW)
                )
            }
        }

        fun send(ctx: Context, action: String, title: String?, text: String?, progress: Int) {
            val intent = Intent(ctx, DownloadService::class.java)
                .setAction(action)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_PROGRESS, progress)
            if (action == ACTION_START) ContextCompat.startForegroundService(ctx, intent) else ctx.startService(intent)
        }
    }

    private var title = "MangaDL"

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureChannel(this)
        intent?.getStringExtra(EXTRA_TITLE)?.let { title = it }
        val text = intent?.getStringExtra(EXTRA_TEXT) ?: ""
        val progress = intent?.getIntExtra(EXTRA_PROGRESS, -1) ?: -1
        when (intent?.action) {
            ACTION_STOP -> {
                ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
                if (text.isNotEmpty()) postSummary(text)
                running = false
                stopSelf()
            }
            ACTION_UPDATE -> if (running) {
                // Без разрешения POST_NOTIFICATIONS (Android 13+) уведомление не видно,
                // но сервис работает — это не ошибка.
                runCatching { NotificationManagerCompat.from(this).notify(ONGOING_ID, ongoing(text, progress)) }
            }
            else -> {
                val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
                } else {
                    0
                }
                ServiceCompat.startForeground(this, ONGOING_ID, ongoing(text, progress), type)
                running = true
            }
        }
        return START_NOT_STICKY // после убийства процесса докачка — при следующем открытии
    }

    override fun onDestroy() {
        running = false
        super.onDestroy()
    }

    private fun openApp(): PendingIntent? {
        val launch = packageManager.getLaunchIntentForPackage(packageName) ?: return null
        return PendingIntent.getActivity(this, 0, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    private fun ongoing(text: String, progress: Int) =
        NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openApp())
            .setProgress(100, progress.coerceIn(0, 100), progress < 0)
            .build()

    private fun postSummary(text: String) {
        val n = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("MangaDL")
            .setContentText(text)
            .setAutoCancel(true)
            .setContentIntent(openApp())
            .build()
        runCatching { NotificationManagerCompat.from(this).notify(SUMMARY_ID, n) }
    }
}
