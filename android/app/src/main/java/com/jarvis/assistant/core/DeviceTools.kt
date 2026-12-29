package com.jarvis.assistant.core

import android.app.ActivityManager
import android.app.SearchManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.AudioManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.StatFs
import android.view.KeyEvent
import java.util.Locale

data class AppEntry(val label: String, val packageName: String)

sealed class LaunchResult {
    data class Opened(val label: String) : LaunchResult()
    object NotFound : LaunchResult()
    data class Failed(val reason: String) : LaunchResult()
}

data class DeviceInfo(
    val model: String,
    val android: String,
    val batteryPercent: Int,
    val charging: Boolean,
    val freeStorageGb: String,
    val totalRamGb: String,
)

/** Real actions on the phone: apps, volume, music keys, flashlight, links, mail drafts, clipboard. */
class DeviceTools(private val context: Context) {
    private val packageManager = context.packageManager
    private val audioManager = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val cameraManager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
    private val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private var cachedApps: List<AppEntry>? = null

    fun installedApps(): List<AppEntry> {
        cachedApps?.let { return it }
        val found = ArrayList<AppEntry>()
        try {
            @Suppress("DEPRECATION")
            val infos = packageManager.queryIntentActivities(
                Intent(Intent.ACTION_MAIN, null).addCategory(Intent.CATEGORY_LAUNCHER),
                0
            )
            for (info in infos) {
                try {
                    val label = info.loadLabel(packageManager).toString().trim()
                    if (label.isNotEmpty()) {
                        found.add(AppEntry(label, info.activityInfo.packageName))
                    }
                } catch (_: Exception) {
                    // Skip apps with unreadable labels.
                }
            }
        } catch (_: Exception) {
            // Package visibility blocked; the list stays empty.
        }
        val unique = found
            .distinctBy { it.packageName + "|" + it.label.lowercase(Locale.US) }
            .sortedBy { it.label.lowercase(Locale.US) }
        cachedApps = unique
        return unique
    }

    fun searchApps(query: String, limit: Int = 12): List<AppEntry> {
        val q = query.trim().lowercase(Locale.US)
        val apps = installedApps()
        if (q.isEmpty()) return apps.take(limit)
        return apps.filter { it.label.lowercase(Locale.US).contains(q) }.take(limit)
    }

    fun launchApp(query: String): LaunchResult {
        val q = query.trim().lowercase(Locale.US)
        if (q.isEmpty()) return LaunchResult.Failed("Which app should I open?")
        val apps = installedApps()
        if (apps.isEmpty()) return LaunchResult.NotFound
        var best: AppEntry? = null
        var bestScore = 0
        for (app in apps) {
            val label = app.label.lowercase(Locale.US)
            val score = when {
                label == q -> 100
                label.startsWith(q) -> 80
                q.startsWith(label) -> 75
                label.contains(q) -> 60
                q.contains(label) -> 50
                else -> tokenScore(label, q)
            }
            if (score > bestScore) {
                bestScore = score
                best = app
            }
        }
        val chosen = best ?: return LaunchResult.NotFound
        return try {
            val intent = packageManager.getLaunchIntentForPackage(chosen.packageName)
                ?: return LaunchResult.NotFound
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
            LaunchResult.Opened(chosen.label)
        } catch (e: Exception) {
            LaunchResult.Failed(e.message ?: "Could not open the app.")
        }
    }

    private fun tokenScore(label: String, q: String): Int {
        val words = q.split(Regex("\\s+")).filter { it.length >= 2 }
        if (words.isEmpty()) return 0
        val hits = words.count { label.contains(it) }
        return when {
            hits == words.size -> 40 + hits
            hits > 0 -> 20 * hits / words.size
            else -> 0
        }
    }

    fun maxVolume(): Int = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)

    fun setVolumePercent(percent: Int): Int {
        val clamped = percent.coerceIn(0, 100)
        val index = Math.round(clamped / 100.0 * maxVolume()).toInt().coerceIn(0, maxVolume())
        try {
            audioManager.setStreamVolume(AudioManager.STREAM_MUSIC, index, AudioManager.FLAG_SHOW_UI)
        } catch (_: Exception) {
            // Some devices block volume changes; the reply still reports the request.
        }
        return clamped
    }

    fun volumeStep(up: Boolean) {
        try {
            audioManager.adjustStreamVolume(
                AudioManager.STREAM_MUSIC,
                if (up) AudioManager.ADJUST_RAISE else AudioManager.ADJUST_LOWER,
                AudioManager.FLAG_SHOW_UI
            )
        } catch (_: Exception) {
            // Ignore.
        }
    }

    fun setMuted(muted: Boolean) {
        try {
            audioManager.adjustStreamVolume(
                AudioManager.STREAM_MUSIC,
                if (muted) AudioManager.ADJUST_MUTE else AudioManager.ADJUST_UNMUTE,
                AudioManager.FLAG_SHOW_UI
            )
        } catch (_: Exception) {
            // Ignore.
        }
    }

    /** Send one media key to the active music player through AudioManager. */
    private fun sendMediaKey(keyCode: Int) {
        try {
            audioManager.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
            audioManager.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))
        } catch (_: Exception) {
            // No active media session, or the device blocks key injection.
        }
    }

    fun mediaNext() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_NEXT)
    }

    fun mediaPrevious() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_PREVIOUS)
    }

    fun mediaPlayPause() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)
    }

    fun mediaPlay() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_PLAY)
    }

    fun mediaPause() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_PAUSE)
    }

    fun mediaStop() {
        sendMediaKey(KeyEvent.KEYCODE_MEDIA_STOP)
    }

    fun setTorch(on: Boolean): Boolean {
        return try {
            val id = cameraManager.cameraIdList.firstOrNull { cameraId ->
                cameraManager.getCameraCharacteristics(cameraId)
                    .get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
            } ?: return false
            cameraManager.setTorchMode(id, on)
            true
        } catch (_: Exception) {
            false
        }
    }

    fun openUrl(url: String): Boolean {
        val normalized = if (url.startsWith("http://", true) || url.startsWith("https://", true)) {
            url
        } else {
            "https://$url"
        }
        return try {
            context.startActivity(
                Intent(Intent.ACTION_VIEW, Uri.parse(normalized)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            true
        } catch (_: Exception) {
            false
        }
    }

    fun webSearch(query: String): Boolean {
        return try {
            context.startActivity(
                Intent(Intent.ACTION_WEB_SEARCH)
                    .putExtra(SearchManager.QUERY, query)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            true
        } catch (_: Exception) {
            openUrl("https://www.google.com/search?q=" + Uri.encode(query))
        }
    }

    fun draftEmail(to: String?, subject: String?, body: String? = null): Boolean {
        return try {
            val uri = Uri.parse(if (to.isNullOrBlank()) "mailto:" else "mailto:" + Uri.encode(to))
            val intent = Intent(Intent.ACTION_SENDTO, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (!subject.isNullOrBlank()) intent.putExtra(Intent.EXTRA_SUBJECT, subject)
            if (!body.isNullOrBlank()) intent.putExtra(Intent.EXTRA_TEXT, body)
            context.startActivity(intent)
            true
        } catch (_: Exception) {
            false
        }
    }

    fun copyToClipboard(text: String): Boolean {
        return try {
            clipboard.setPrimaryClip(ClipData.newPlainText("Jarvis", text))
            true
        } catch (_: Exception) {
            false
        }
    }

    fun readClipboard(): String? {
        return try {
            val clip = clipboard.primaryClip ?: return null
            if (clip.itemCount == 0) return null
            clip.getItemAt(0).coerceToText(context)?.toString()?.trim()?.ifEmpty { null }
        } catch (_: Exception) {
            null
        }
    }

    fun deviceInfo(): DeviceInfo {
        var battery = -1
        var charging = false
        try {
            val batteryManager = context.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
            if (batteryManager != null) {
                battery = batteryManager.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
                val status = batteryManager.getIntProperty(BatteryManager.BATTERY_PROPERTY_STATUS)
                charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
                    status == BatteryManager.BATTERY_STATUS_FULL
            }
        } catch (_: Exception) {
            // Battery data unavailable.
        }
        var freeGb = "0"
        try {
            val stat = StatFs(Environment.getDataDirectory().path)
            freeGb = String.format(Locale.US, "%.1f", stat.availableBytes / (1024.0 * 1024.0 * 1024.0))
        } catch (_: Exception) {
            // Storage data unavailable.
        }
        var ramGb = "0"
        try {
            val activityManager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            val memory = ActivityManager.MemoryInfo()
            activityManager.getMemoryInfo(memory)
            ramGb = String.format(Locale.US, "%.1f", memory.totalMem / (1024.0 * 1024.0 * 1024.0))
        } catch (_: Exception) {
            // Memory data unavailable.
        }
        return DeviceInfo(
            model = Build.MODEL?.ifBlank { "Android device" } ?: "Android device",
            android = Build.VERSION.RELEASE ?: "?",
            batteryPercent = battery,
            charging = charging,
            freeStorageGb = freeGb,
            totalRamGb = ramGb,
        )
    }
}
