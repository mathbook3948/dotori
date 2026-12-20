package io.github.mathbook3948.dotori.stay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

// Keeps the app's process, and with it the line to the PC, alive while the app is in the
// background, so the PC's notices arrive as lines. Android asks for a notification of its own
// while it runs, which sits in the quietest channel.
class StayService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val title = intent?.getStringExtra(TITLE).orEmpty()
    val text = intent?.getStringExtra(TEXT).orEmpty()
    val channelName = intent?.getStringExtra(CHANNEL_NAME).orEmpty()
    val manager = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(CHANNEL, channelName, NotificationManager.IMPORTANCE_MIN)
      channel.setShowBadge(false)
      manager.createNotificationChannel(channel)
    }
    val opens = packageManager.getLaunchIntentForPackage(packageName)?.let {
      PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
    }
    val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      Notification.Builder(this, CHANNEL)
    } else {
      @Suppress("DEPRECATION")
      Notification.Builder(this)
    }
    val notification = builder
      .setContentTitle(title)
      .setContentText(text)
      .setSmallIcon(applicationInfo.icon)
      .setOngoing(true)
      .setShowWhen(false)
      .setContentIntent(opens)
      .setCategory(Notification.CATEGORY_SERVICE)
      .build()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
    } else {
      startForeground(ID, notification)
    }
    running = true
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    running = false
    super.onDestroy()
  }

  companion object {
    private const val ID = 4782
    private const val CHANNEL = "stay"
    private const val TITLE = "title"
    private const val TEXT = "text"
    private const val CHANNEL_NAME = "channel"

    @Volatile
    var running = false
      private set

    fun start(context: Context, title: String, text: String, channel: String): Boolean {
      val intent = Intent(context, StayService::class.java)
        .putExtra(TITLE, title)
        .putExtra(TEXT, text)
        .putExtra(CHANNEL_NAME, channel)
      return try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          context.startForegroundService(intent)
        } else {
          context.startService(intent)
        }
        true
      } catch (refused: IllegalStateException) {
        false
      } catch (refused: SecurityException) {
        false
      }
    }

    fun stop(context: Context) {
      context.stopService(Intent(context, StayService::class.java))
    }
  }
}
