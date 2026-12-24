package dev.ksnexus.rugenhost

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread

/** How the last backup, restore or deletion ended, until the screen shows it. */
sealed interface DataResult {
    data class BackedUp(val name: String) : DataResult
    data class Staged(val info: BackupInfo) : DataResult
    data class Restored(val info: BackupInfo) : DataResult
    data object Deleted : DataResult
    data class Failed(val kind: ServerData.Kind?) : DataResult
}

/**
 * One backup, restore or deletion at a time, off the main thread. It outlives
 * the screen: a turned phone finds the result waiting. Main thread only.
 */
object DataTasks {
    private val main = Handler(Looper.getMainLooper())
    var busy = false
        private set
    private var result: DataResult? = null
    private var listener: (() -> Unit)? = null

    /** Called when something changed; null stops it. */
    fun observe(changed: (() -> Unit)?) {
        listener = changed
        changed?.invoke()
    }

    fun takeResult(): DataResult? = result.also { result = null }

    fun data(context: Context) = ServerData(
        serverBinary = File(context.applicationInfo.nativeLibraryDir, "librugen_server.so"),
        dataDir = dataDir(context),
        tempDir = context.cacheDir,
    )

    fun dataDir(context: Context) = File(context.filesDir, "rugen")

    fun backup(context: Context, to: Uri, info: BackupInfo) = run(context) { app ->
        try {
            val out = app.contentResolver.openOutputStream(to, "wt") ?: throw IOException("no output")
            out.use { data(app).backup(info, it) }
        } catch (e: Exception) {
            // the picker already created the file: a broken one must not pass for a backup
            try {
                DocumentsContract.deleteDocument(app.contentResolver, to)
            } catch (_: Exception) {
                HostState.log("data: could not delete the unfinished backup")
            }
            throw e
        }
        DataResult.BackedUp(info.name)
    }

    fun stage(context: Context, from: Uri) = run(context) { app ->
        val input = app.contentResolver.openInputStream(from) ?: throw IOException("no input")
        DataResult.Staged(input.use { data(app).stage(it) })
    }

    fun install(context: Context, info: BackupInfo) = run(context) { app ->
        data(app).install()
        DataResult.Restored(info)
    }

    fun delete(context: Context) = run(context) { app ->
        data(app).delete()
        DataResult.Deleted
    }

    private fun run(context: Context, action: (Context) -> DataResult) {
        if (busy) return
        busy = true
        listener?.invoke()
        val app = context.applicationContext
        thread(name = "rugen-data") {
            val end = try {
                action(app)
            } catch (e: Exception) {
                HostState.log("data: $e")
                DataResult.Failed((e as? ServerData.Problem)?.kind)
            }
            main.post {
                busy = false
                result = end
                listener?.invoke()
            }
        }
    }
}
