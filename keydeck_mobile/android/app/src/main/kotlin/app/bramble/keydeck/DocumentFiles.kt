package app.bramble.keydeck

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import io.flutter.plugin.common.MethodChannel
import java.io.File

/**
 * Documents other apps hand over (Open with, a file manager's tap, Share): each is copied into
 * the app's cache under its own name for the engine to open, and where it came from is kept so
 * File > Save can write it back when the provider lets the app write there.
 *
 * Channel "<app>/files": "incoming" (the document the app was started with, once; null when
 * none), "writeBack" {uri, path} (the saved copy's bytes into the original: true when written),
 * "device" (this phone's name, for sync's conflict copies). To Dart: "incoming" with a document
 * handed over while the app runs. A document is {path, name, mime, uri, writable} or {error, name}.
 */
class DocumentFiles(private val activity: Activity, private val channel: MethodChannel) {
    /** The document the app was started with, until Dart asks for it. */
    private var pending: Intent? = null

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "incoming" -> {
                    val i = pending
                    pending = null
                    if (i == null) result.success(null) else read(i) { result.success(it) }
                }
                "writeBack" -> {
                    val uri = call.argument<String>("uri") ?: ""
                    val path = call.argument<String>("path") ?: ""
                    Thread {
                        val ok = writeBack(Uri.parse(uri), File(path))
                        activity.runOnUiThread { result.success(ok) }
                    }.start()
                }
                "device" -> {
                    val n = android.provider.Settings.Global.getString(activity.contentResolver, "device_name")
                    result.success(if (n.isNullOrBlank()) "${Build.MANUFACTURER} ${Build.MODEL}" else n)
                }
                else -> result.notImplemented()
            }
        }
    }

    /** The intent the activity was started with (not one replayed from Recents). */
    fun started(intent: Intent?) {
        if (intent != null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0 && uriOf(intent) != null) pending = intent
    }

    /** A document handed over while the app runs (onNewIntent). */
    fun received(intent: Intent) {
        if (uriOf(intent) == null) return
        read(intent) { if (it != null) channel.invokeMethod("incoming", it) }
    }

    private fun uriOf(intent: Intent): Uri? = when (intent.action) {
        Intent.ACTION_VIEW, Intent.ACTION_EDIT -> intent.data
        Intent.ACTION_SEND -> if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_STREAM)
        else -> null
    }

    /** The document copied into the cache (on a thread), then `done` with it on the main thread. */
    private fun read(intent: Intent, done: (Map<String, Any?>?) -> Unit) {
        val uri = uriOf(intent) ?: return done(null)
        val cr = activity.contentResolver
        var writable = false
        if (uri.scheme == "content") {
            // (kept across restarts when the provider offers it, so Save can still write back)
            val granted = intent.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            if (intent.flags and Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION != 0 && granted != 0) {
                try {
                    cr.takePersistableUriPermission(uri, granted)
                } catch (e: Exception) {
                }
            }
            // (a shared copy is the sender's: never written back)
            writable = intent.action != Intent.ACTION_SEND &&
                activity.checkCallingOrSelfUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED
        } else if (uri.scheme == "file") {
            writable = intent.action != Intent.ACTION_SEND && File(uri.path ?: "").canWrite()
        }
        val mime = intent.type ?: try { cr.getType(uri) } catch (e: Exception) { null }
        Thread {
            val name = safeName(displayName(uri) ?: uri.lastPathSegment?.substringAfterLast('/') ?: "Document")
            val answer: Map<String, Any?> = try {
                val dir = File(activity.cacheDir, "incoming/${System.currentTimeMillis()}")
                dir.mkdirs()
                val out = File(dir, name)
                (cr.openInputStream(uri) ?: throw java.io.IOException("the file couldn’t be read")).use { input -> out.outputStream().use { input.copyTo(it) } }
                mapOf("path" to out.path, "name" to name, "mime" to mime, "uri" to uri.toString(), "writable" to writable)
            } catch (e: Exception) {
                mapOf("error" to (e.message ?: e.toString()), "name" to name)
            }
            activity.runOnUiThread { done(answer) }
        }.start()
    }

    private fun displayName(uri: Uri): String? {
        if (uri.scheme == "file") return uri.lastPathSegment
        return try {
            activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getString(0) else null
            }
        } catch (e: Exception) {
            null
        }
    }

    /** A name for a file of the app's: no folders, nothing hidden. */
    private fun safeName(n: String): String {
        val s = n.replace('/', '_').replace('\u0000', '_').trim().trimStart('.')
        return s.ifEmpty { "Document" }
    }

    /** The saved copy written over the original (truncated first; never half-written over it by a mode that keeps the old tail). */
    private fun writeBack(uri: Uri, file: File): Boolean {
        if (!file.isFile) return false
        if (uri.scheme == "file") {
            return try {
                file.copyTo(File(uri.path ?: return false), overwrite = true)
                true
            } catch (e: Exception) {
                false
            }
        }
        for (mode in arrayOf("wt", "rwt")) {
            try {
                val out = activity.contentResolver.openOutputStream(uri, mode) ?: continue
                out.use { o -> file.inputStream().use { it.copyTo(o) } }
                return true
            } catch (e: Exception) {
                android.util.Log.w("Bramble", "couldn't write back to $uri ($mode): $e")
            }
        }
        return false
    }
}
