package app.bramble.letters

import android.content.Intent
import android.net.Uri
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    /** Documents other apps hand over, and Save writing back to them. */
    private var files: DocumentFiles? = null

    /** The clipboard's rich text (a page or a document copied with its formatting) as HTML, for Paste. */
    private fun clipHtml(): String? {
        val clip = (getSystemService(CLIPBOARD_SERVICE) as android.content.ClipboardManager).primaryClip ?: return null
        return (0 until clip.itemCount).firstNotNullOfOrNull { clip.getItemAt(it).htmlText }
    }

    // web pages the app opens (Support Development…): the system's browser
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        files = DocumentFiles(this, MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "app.bramble.letters/files")).also { it.started(intent) }
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "app.bramble.letters/open").setMethodCallHandler { call, result ->
            if (call.method == "url") {
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(call.arguments as String)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    result.success(true)
                } catch (e: Exception) {
                    result.success(false)
                }
            } else if (call.method == "clipHtml") {
                result.success(clipHtml())
            } else {
                result.notImplemented()
            }
        }
    }

    // (singleTask: Open with while the app runs comes here rather than to a second window)
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        files?.received(intent)
    }
}
