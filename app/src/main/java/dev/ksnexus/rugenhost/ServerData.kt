package dev.ksnexus.rugenhost

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.Properties
import java.util.concurrent.TimeUnit
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import kotlin.concurrent.thread

/** What a backup says about itself; `color` is null in those made before 0.1.8, `rules` before 0.1.12. */
data class BackupInfo(
    val name: String,
    val motd: String,
    val color: String?,
    val rules: String?,
    val createdMillis: Long,
)

/**
 * The server's data on disk: back it up, restore it, delete it.
 *
 * A backup is a ZIP with the database (accounts, ranking, history), the
 * signing key (the server's identity) and `backup.properties`. The packages
 * directory is a cache players fill again, so it stays out.
 *
 * The database is only ever copied by rugen-server's own `--backup`: recent
 * writes live in a side file, even after the server stopped, and a plain copy
 * of `rugen.db` would lose them. No Android classes here, so it runs on a
 * desktop JVM as well.
 */
class ServerData(private val serverBinary: File, private val dataDir: File, private val tempDir: File) {
    class Problem(val kind: Kind, detail: String = "") : Exception("$kind $detail")

    enum class Kind { EMPTY, NOT_A_BACKUP, DAMAGED, NEWER, NO_SPACE, SERVER }

    // next to dataDir, so that swapping them is a rename
    private val staged = File(dataDir.path + ".new")
    private val replaced = File(dataDir.path + ".old")
    private val work = File(tempDir, "server-data")

    val exists get() = File(dataDir, DATABASE).isFile

    /** Finishes a restore the phone interrupted between its two renames, and drops one never confirmed. */
    fun recover() {
        discard()
        if (!dataDir.exists() && replaced.exists()) replaced.renameTo(dataDir)
        replaced.deleteRecursively()
    }

    /** Works while the server runs. */
    fun backup(info: BackupInfo, out: OutputStream) = inWork {
        val key = File(dataDir, SIGNING_KEY)
        if (!exists || !key.isFile) throw Problem(Kind.EMPTY)
        val copy = File(work, DATABASE)
        copyDatabase(dataDir, copy)
        val about = Properties().apply {
            setProperty("format", FORMAT.toString())
            setProperty("name", info.name)
            setProperty("motd", info.motd)
            info.color?.let { setProperty("color", it) }
            info.rules?.let { setProperty("rules", it) }
            setProperty("created", info.createdMillis.toString())
        }
        ZipOutputStream(out).use { zip ->
            zip.putNextEntry(ZipEntry(ABOUT))
            about.store(zip, null)
            for (file in listOf(copy, key)) {
                zip.putNextEntry(ZipEntry(file.name))
                file.inputStream().use { it.copyTo(zip) }
            }
        }
    }

    /** Unpacks and checks a backup beside the current data, which stays as it is. */
    fun stage(input: InputStream): BackupInfo = inWork {
        staged.deleteRecursively()
        try {
            val unpacked = File(work, "unpacked").apply { mkdirs() }
            unpack(input, unpacked)
            val info = about(File(unpacked, ABOUT))
            val database = File(unpacked, DATABASE)
            val key = File(unpacked, SIGNING_KEY)
            if (!database.isFile || !key.isFile) throw Problem(Kind.NOT_A_BACKUP)
            if (!KEY.matches(key.readText().trim())) throw Problem(Kind.DAMAGED, SIGNING_KEY)
            val version = schema(database)
            if (version < 1) throw Problem(Kind.DAMAGED, DATABASE)
            // the server opens a database newer than itself without a word
            val fresh = File(work, "fresh.db")
            copyDatabase(File(work, "fresh").apply { mkdirs() }, fresh)
            if (version > schema(fresh)) throw Problem(Kind.NEWER)

            staged.mkdirs()
            try {
                // reads every page, so a broken database is found here
                copyDatabase(unpacked, File(staged, DATABASE))
            } catch (e: Problem) {
                throw if (e.kind == Kind.SERVER) Problem(Kind.DAMAGED, e.message.orEmpty()) else e
            }
            val installed = File(staged, SIGNING_KEY)
            key.copyTo(installed)
            installed.setReadable(false, false)
            installed.setReadable(true, true)
            info
        } catch (e: Exception) {
            staged.deleteRecursively()
            throw e
        }
    }

    /** Puts the staged backup in place of the current data. The server must be stopped. */
    fun install() {
        if (!File(staged, DATABASE).isFile) throw Problem(Kind.SERVER, "nothing staged")
        replaced.deleteRecursively()
        if (dataDir.exists() && !dataDir.renameTo(replaced)) throw IOException("rename $dataDir")
        if (!staged.renameTo(dataDir)) {
            replaced.renameTo(dataDir)
            throw IOException("rename $staged")
        }
        replaced.deleteRecursively()
    }

    fun discard() {
        staged.deleteRecursively()
    }

    /** Deletes accounts, ranking, history and identity for good. The server must be stopped. */
    fun delete() {
        discard()
        replaced.deleteRecursively()
        if (dataDir.exists() && !dataDir.deleteRecursively()) throw IOException("delete $dataDir")
    }

    private fun <T> inWork(action: () -> T): T {
        work.deleteRecursively()
        work.mkdirs()
        try {
            return action()
        } finally {
            work.deleteRecursively()
        }
    }

    private fun unpack(input: InputStream, into: File) {
        val zip = ZipInputStream(input)
        var room = tempDir.usableSpace - SPARE_BYTES
        val buffer = ByteArray(1 shl 16)
        var found = false
        try {
            while (true) {
                val entry = zip.nextEntry ?: break
                // only these names, so an entry can never point outside
                val name = NAMES.find { it == entry.name } ?: continue
                found = true
                File(into, name).outputStream().use { out ->
                    var left = if (name == DATABASE) Long.MAX_VALUE else SMALL_FILE
                    while (true) {
                        val n = zip.read(buffer)
                        if (n < 0) break
                        left -= n
                        room -= n
                        if (left < 0) throw Problem(Kind.NOT_A_BACKUP, name)
                        if (room < 0) throw Problem(Kind.NO_SPACE)
                        out.write(buffer, 0, n)
                    }
                }
            }
        } catch (e: IOException) {
            // a cut download or a wrong checksum
            throw Problem(if (found) Kind.DAMAGED else Kind.NOT_A_BACKUP, e.message.orEmpty())
        } catch (_: IllegalArgumentException) {
            throw Problem(Kind.NOT_A_BACKUP) // names no ZIP of ours has
        }
    }

    private fun about(file: File): BackupInfo {
        if (!file.isFile) throw Problem(Kind.NOT_A_BACKUP)
        val about = Properties()
        try {
            file.inputStream().use { about.load(it) }
        } catch (_: IllegalArgumentException) {
            throw Problem(Kind.DAMAGED, ABOUT)
        }
        val format = about.getProperty("format")?.toIntOrNull() ?: throw Problem(Kind.NOT_A_BACKUP)
        if (format > FORMAT) throw Problem(Kind.NEWER)
        return BackupInfo(
            about.getProperty("name").orEmpty(),
            about.getProperty("motd").orEmpty(),
            about.getProperty("color"),
            about.getProperty("rules"),
            about.getProperty("created")?.toLongOrNull() ?: 0,
        )
    }

    /** SQLite's `user_version`, from the file header; 0 when it is no database. */
    private fun schema(database: File): Int {
        val header = ByteArray(64)
        val whole = database.inputStream().use { input ->
            var n = 0
            while (n < header.size) {
                val more = input.read(header, n, header.size - n)
                if (more < 0) break
                n += more
            }
            n == header.size
        }
        val magic = "SQLite format 3\u0000".toByteArray()
        if (!whole || !header.copyOf(magic.size).contentEquals(magic)) return 0
        return (60..63).fold(0) { v, i -> (v shl 8) or (header[i].toInt() and 0xff) }
    }

    /** A whole, consistent copy of the database in [from], made by the server itself. */
    private fun copyDatabase(from: File, to: File) {
        val size = File(from, DATABASE).length() + File(from, "$DATABASE-wal").length()
        if (tempDir.usableSpace < size * 2 + SPARE_BYTES) throw Problem(Kind.NO_SPACE)
        val builder = ProcessBuilder(serverBinary.path, "--backup", to.path)
            .directory(work).redirectErrorStream(true)
        builder.environment().apply {
            put("HOME", work.path)
            put("TMPDIR", work.path)
            put("RUGEN_DATA", from.path)
        }
        val process = builder.start()
        val output = StringBuilder()
        val reader = thread(name = "rugen-backup-log", isDaemon = true) {
            try {
                process.inputStream.bufferedReader().forEachLine { output.append(it).append('\n') }
            } catch (_: IOException) {
                // the pipe closes under the reader when the process is ended
            }
        }
        if (!process.waitFor(5, TimeUnit.MINUTES)) {
            process.destroyForcibly()
            throw Problem(Kind.SERVER, "timeout")
        }
        reader.join(1000)
        if (process.exitValue() != 0 || schema(to) < 1) throw Problem(Kind.SERVER, output.toString().trim())
    }

    private companion object {
        const val FORMAT = 1
        const val ABOUT = "backup.properties"
        const val DATABASE = "rugen.db"
        const val SIGNING_KEY = "signing.key"
        val NAMES = listOf(ABOUT, DATABASE, SIGNING_KEY)
        val KEY = Regex("[0-9a-fA-F]{64}")
        const val SMALL_FILE = 64L * 1024
        const val SPARE_BYTES = 20L * 1024 * 1024
    }
}
