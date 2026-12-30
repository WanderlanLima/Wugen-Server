package dev.ksnexus.rugenhost

import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URL
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

enum class Phase { STOPPED, STARTING, CONNECTING, ONLINE, RECONNECTING, STOPPING, FAILED }

data class HostStatus(
    val phase: Phase = Phase.STOPPED,
    val url: String? = null,
    val counts: ServerCounts = ServerCounts(0, 0, 0),
    val error: String? = null,
)

data class ServerCounts(val online: Int, val rooms: Int, val matches: Int)

private val TUNNEL_URL = Regex("""https://(?!api\.)[a-z0-9-]+\.trycloudflare\.com""")

/** The published address is forgotten after some hours: say it again. */
private val ANNOUNCE_EVERY = TimeUnit.MINUTES.toNanos(30)
private val ANNOUNCE_RETRY = TimeUnit.MINUTES.toNanos(1)

/** The public address in a line of cloudflared's log, if it has one. */
fun tunnelUrl(line: String): String? = TUNNEL_URL.find(line)?.value

/** Player counts of rugen-server's `/health`; null when it is something else. */
fun serverCounts(health: String): ServerCounts? {
    fun field(name: String) = Regex(""""$name":(\d{1,9})\b""").find(health)?.groupValues?.get(1)?.toInt()
    return ServerCounts(
        online = field("online") ?: return null,
        rooms = field("rooms") ?: return null,
        matches = field("matches") ?: return null,
    )
}

/**
 * One run of the server and its tunnel. All work happens on one thread, which
 * is also the only one that starts and ends the two processes. No Android
 * classes here, so it runs on a desktop JVM as well.
 */
class HostSession(
    private val serverBinary: File,
    private val tunnelBinary: File,
    private val dataDir: File,
    private val tempDir: File,
    private val name: String,
    private val motd: String,
    private val color: String,
    private val fightRules: String,
    private val rankedLife: Int,
    private val log: (String) -> Unit,
    private val publish: (HostStatus) -> Unit,
) {
    private class Failure(message: String) : Exception(message)

    private val stop = CountDownLatch(1)
    @Volatile private var url: String? = null

    fun start() {
        thread(name = "rugen-host") { run() }
    }

    fun requestStop() = stop.countDown()

    private fun run() {
        val processes = mutableListOf<Process>()
        var end = HostStatus()
        try {
            serve(processes)
        } catch (e: Failure) {
            end = HostStatus(Phase.FAILED, error = e.message)
        } catch (e: IOException) {
            end = HostStatus(Phase.FAILED, error = e.message ?: e.toString())
        }
        publish(HostStatus(Phase.STOPPING))
        // the tunnel first: nobody should reach a server that is closing
        for (p in processes.asReversed()) {
            p.destroy()
            if (!p.waitFor(5, TimeUnit.SECONDS)) p.destroyForcibly()
        }
        end.error?.let { log("host: $it") }
        publish(end)
    }

    private fun serve(processes: MutableList<Process>) {
        publish(HostStatus(Phase.STARTING))
        val serverPort = freePort()
        // Listening on loopback only: every player comes through the tunnel, so
        // the client address headers the server trusts are set by Cloudflare.
        val server = spawn(
            "server", listOf(serverBinary.path),
            mapOf(
                "RUGEN_BIND" to "127.0.0.1:$serverPort",
                "RUGEN_UDP_BIND" to "off",
                "RUGEN_DATA" to dataDir.path,
                "RUGEN_NAME" to name,
                "RUGEN_MOTD" to motd,
                "RUGEN_COLOR" to color,
                "RUGEN_FIGHT_RULES" to fightRules,
                "RUGEN_RANKED_LIFE" to rankedLife.toString(),
                "RUGEN_PKG_MAX_TOTAL" to "1GB",
                "RUST_LOG" to "info",
            ),
        ) {}
        processes += server
        val healthUrl = "http://127.0.0.1:$serverPort/health"
        if (!waitFor(30, server, "o servidor") { get(healthUrl)?.let(::serverCounts) != null }) return

        publish(HostStatus(Phase.CONNECTING))
        val metricsPort = freePort()
        val tunnel = spawn(
            "tunnel",
            listOf(
                tunnelBinary.path, "tunnel", "--no-autoupdate",
                "--metrics", "127.0.0.1:$metricsPort",
                "--url", "http://127.0.0.1:$serverPort",
            ),
            emptyMap(),
        ) { line -> if (url == null) url = tunnelUrl(line) }
        processes += tunnel
        val readyUrl = "http://127.0.0.1:$metricsPort/ready"
        if (!waitFor(90, tunnel, "o túnel") { url != null && get(readyUrl) != null }) return

        // tells the players' games, by this server's key, where it is now
        var announce: Process? = null
        var announceAt = System.nanoTime()

        do {
            if (!server.isAlive) throw Failure("o servidor encerrou (código ${server.exitValue()})")
            if (!tunnel.isAlive) throw Failure("o túnel encerrou (código ${tunnel.exitValue()})")
            val phase = if (get(readyUrl) != null) Phase.ONLINE else Phase.RECONNECTING
            val counts = get(healthUrl)?.let(::serverCounts) ?: ServerCounts(0, 0, 0)
            publish(HostStatus(phase, url, counts))
            announce?.takeIf { !it.isAlive }?.let {
                val wait = if (it.exitValue() == 0) ANNOUNCE_EVERY else ANNOUNCE_RETRY
                announceAt = System.nanoTime() + wait
                processes -= it
                announce = null
            }
            if (phase == Phase.ONLINE && announce == null && System.nanoTime() - announceAt >= 0) {
                announce = spawn(
                    "announce", listOf(serverBinary.path, "--announce", url!!),
                    mapOf("RUGEN_DATA" to dataDir.path, "RUST_LOG" to "info"),
                ) {}.also { processes += it }
            }
        } while (!stop.await(3, TimeUnit.SECONDS))
    }

    /** Polls until [ready]; false when the user asked to stop meanwhile. */
    private fun waitFor(seconds: Long, process: Process, what: String, ready: () -> Boolean): Boolean {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(seconds)
        while (!ready()) {
            if (!process.isAlive) throw Failure("$what encerrou ao iniciar (código ${process.exitValue()})")
            if (System.nanoTime() > deadline) throw Failure("$what não respondeu em $seconds segundos")
            if (stop.await(300, TimeUnit.MILLISECONDS)) return false
        }
        return true
    }

    private fun spawn(
        tag: String,
        command: List<String>,
        environment: Map<String, String>,
        onLine: (String) -> Unit,
    ): Process {
        val builder = ProcessBuilder(command).directory(dataDir).redirectErrorStream(true)
        builder.environment().apply {
            put("HOME", dataDir.path)
            put("TMPDIR", tempDir.path)
            putAll(environment)
        }
        val process = builder.start()
        thread(name = "rugen-log-$tag", isDaemon = true) {
            try {
                process.inputStream.bufferedReader().forEachLine {
                    log("$tag: $it")
                    onLine(it)
                }
            } catch (_: IOException) {
                // the pipe closes under the reader when the process is ended
            }
        }
        return process
    }

    private fun freePort(): Int =
        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { it.localPort }

    /** Body of a 200 answer, else null. */
    private fun get(address: String): String? {
        val connection = URL(address).openConnection() as HttpURLConnection
        connection.connectTimeout = 2000
        connection.readTimeout = 2000
        return try {
            if (connection.responseCode == 200) {
                connection.inputStream.bufferedReader().use { it.readText() }
            } else {
                null
            }
        } catch (_: IOException) {
            null
        } finally {
            connection.disconnect()
        }
    }
}
