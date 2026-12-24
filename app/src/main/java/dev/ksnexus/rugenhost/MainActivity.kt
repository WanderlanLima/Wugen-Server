package dev.ksnexus.rugenhost

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.TextView
import android.widget.Toast

class MainActivity : Activity() {
    private lateinit var name: EditText
    private lateinit var motd: EditText
    private lateinit var toggle: Button
    private val onStatus: (HostStatus) -> Unit = ::show

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        name = findViewById(R.id.name)
        motd = findViewById(R.id.motd)
        toggle = findViewById(R.id.toggle)
        if (savedInstanceState == null) {
            val saved = getPreferences(MODE_PRIVATE)
            name.setText(saved.getString("name", getString(R.string.default_name)))
            motd.setText(saved.getString("motd", ""))
        }
        toggle.setOnClickListener { toggleServer() }
        findViewById<Button>(R.id.play).setOnClickListener { HostState.status.url?.let(::play) }
        findViewById<Button>(R.id.copy).setOnClickListener { HostState.status.url?.let(::copy) }
        findViewById<Button>(R.id.share).setOnClickListener { HostState.status.url?.let(::share) }
        findViewById<Button>(R.id.copy_log).setOnClickListener { copy(HostState.logText()) }
        findViewById<Button>(R.id.battery).setOnClickListener { openBatterySettings() }
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
    }

    override fun onStart() {
        super.onStart()
        HostState.observe(onStatus)
    }

    override fun onStop() {
        HostState.unobserve(onStatus)
        super.onStop()
    }

    private fun toggleServer() {
        if (!isIdle(HostState.status)) {
            HostService.stop(this)
            return
        }
        val serverName = name.text.toString().trim().ifEmpty { getString(R.string.default_name) }
        val message = motd.text.toString().trim()
        getPreferences(MODE_PRIVATE).edit().putString("name", serverName).putString("motd", message).apply()
        HostService.start(this, serverName, message)
    }

    private fun isIdle(status: HostStatus) = status.phase == Phase.STOPPED || status.phase == Phase.FAILED

    private fun show(status: HostStatus) {
        val idle = isIdle(status)
        name.isEnabled = idle
        motd.isEnabled = idle
        toggle.isEnabled = status.phase != Phase.STOPPING
        toggle.setText(if (idle) R.string.start else R.string.stop)
        findViewById<TextView>(R.id.status).text = statusText(this, status)
        findViewById<View>(R.id.online).visibility = if (status.url == null) View.GONE else View.VISIBLE
        findViewById<TextView>(R.id.url).text = status.url.orEmpty()
        findViewById<TextView>(R.id.counts).text =
            getString(R.string.counts, status.counts.online, status.counts.rooms, status.counts.matches)
    }

    private fun copy(text: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("rugen", text))
        Toast.makeText(this, R.string.copied, Toast.LENGTH_SHORT).show()
    }

    /** This server in Wugen, which adds it to its list; without the game, where to get it. */
    private fun play(url: String) {
        val link = Uri.parse("rugen://server/${Uri.parse(url).host}")
        try {
            startActivity(Intent(Intent.ACTION_VIEW, link).setPackage(GAME_PACKAGE))
        } catch (_: ActivityNotFoundException) {
            AlertDialog.Builder(this)
                .setTitle(R.string.no_game)
                .setMessage(R.string.no_game_body)
                .setPositiveButton(R.string.download) { _, _ -> browse(GAME_APK) }
                .setNegativeButton(R.string.cancel, null)
                .show()
        }
    }

    private fun browse(address: String) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(address)))
        } catch (_: ActivityNotFoundException) {
            copy(address) // no browser: the link can still be pasted somewhere
        }
    }

    private fun share(url: String) {
        val send = Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_TEXT, getString(R.string.share_text, url))
        startActivity(Intent.createChooser(send, getString(R.string.share)))
    }

    private fun openBatterySettings() {
        try {
            startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        } catch (_: ActivityNotFoundException) {
            startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }

    private companion object {
        const val GAME_PACKAGE = "io.github.wanderlanlima.wugen"
        const val GAME_APK =
            "https://github.com/WanderlanLima/Wugen-engine/releases/download/android-latest/wugen-android.apk"
    }
}
