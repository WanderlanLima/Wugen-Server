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
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : Activity() {
    private lateinit var name: EditText
    private lateinit var motd: EditText
    private lateinit var toggle: Button
    private lateinit var colors: LinearLayout
    private var color = ServerColor.BLUE
    private val onStatus: (HostStatus) -> Unit = ::show

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        name = findViewById(R.id.name)
        motd = findViewById(R.id.motd)
        toggle = findViewById(R.id.toggle)
        colors = findViewById(R.id.colors)
        val saved = getPreferences(MODE_PRIVATE)
        for (choice in ServerColor.entries) colors.addView(swatch(choice))
        pickColor(ServerColor.of(saved.getString("color", null)))
        if (savedInstanceState == null) {
            name.setText(saved.getString("name", getString(R.string.default_name)))
            motd.setText(saved.getString("motd", ""))
        }
        toggle.setOnClickListener { toggleServer() }
        findViewById<Button>(R.id.rules).setOnClickListener {
            startActivity(Intent(this, RulesActivity::class.java))
        }
        findViewById<Button>(R.id.play).setOnClickListener { HostState.status.url?.let(::play) }
        findViewById<Button>(R.id.copy).setOnClickListener { HostState.status.url?.let(::copy) }
        findViewById<Button>(R.id.share).setOnClickListener { HostState.status.url?.let(::share) }
        findViewById<Button>(R.id.copy_log).setOnClickListener { copy(HostState.logText()) }
        findViewById<Button>(R.id.battery).setOnClickListener { openBatterySettings() }
        findViewById<Button>(R.id.backup).setOnClickListener { chooseBackupFile() }
        findViewById<Button>(R.id.restore).setOnClickListener { chooseRestoreFile() }
        findViewById<Button>(R.id.delete).setOnClickListener { askDelete() }
        if (savedInstanceState == null && !DataTasks.busy && isIdle(HostState.status)) {
            DataTasks.data(this).recover()
        }
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
    }

    override fun onStart() {
        super.onStart()
        showRules()
        HostState.observe(onStatus)
        DataTasks.observe(::showData)
    }

    override fun onStop() {
        HostState.unobserve(onStatus)
        DataTasks.observe(null)
        super.onStop()
    }

    private fun toggleServer() {
        if (!isIdle(HostState.status)) {
            HostService.stop(this)
            return
        }
        if (DataTasks.busy) return
        val serverName = name.text.toString().trim().ifEmpty { getString(R.string.default_name) }
        val message = motd.text.toString().trim()
        saveNames(serverName, message)
        HostService.start(this, serverName, message, color.id, FightRules.load(this).names)
    }

    private fun showRules() {
        findViewById<TextView>(R.id.rules_now).text = FightRules.load(this).title(this)
    }

    private fun swatch(choice: ServerColor) = View(this).apply {
        val gap = dp(1)
        layoutParams = LinearLayout.LayoutParams(0, dp(48), 1f).apply { setMargins(gap, 0, gap, 0) }
        contentDescription = getString(choice.label)
        isFocusable = true
        setOnClickListener { pickColor(choice) }
    }

    private fun pickColor(choice: ServerColor) {
        color = choice
        getPreferences(MODE_PRIVATE).edit().putString("color", choice.id).apply()
        findViewById<TextView>(R.id.color_name).text = getString(R.string.label_color, getString(choice.label))
        for ((i, each) in ServerColor.entries.withIndex()) {
            val view = colors.getChildAt(i)
            view.isSelected = each == choice
            view.background = ColorSlab(each.rgb, each == choice)
        }
    }

    private fun dp(n: Int) = (n * resources.displayMetrics.density).toInt()

    private fun saveNames(serverName: String, message: String) {
        getPreferences(MODE_PRIVATE).edit().putString("name", serverName).putString("motd", message).apply()
    }

    private fun isIdle(status: HostStatus) = status.phase == Phase.STOPPED || status.phase == Phase.FAILED

    private fun show(status: HostStatus) {
        val idle = isIdle(status)
        name.isEnabled = idle
        motd.isEnabled = idle
        findViewById<View>(R.id.rules).isEnabled = idle
        for (i in 0 until colors.childCount) colors.getChildAt(i).isEnabled = idle
        toggle.setText(if (idle) R.string.start else R.string.stop)
        toggle.setBackgroundResource(if (idle) R.drawable.slab_primary else R.drawable.slab_danger)
        findViewById<TextView>(R.id.status).text = statusText(this, status)
        findViewById<View>(R.id.online).visibility = if (status.url == null) View.GONE else View.VISIBLE
        findViewById<TextView>(R.id.url).text = status.url.orEmpty()
        findViewById<View>(R.id.lamp).background = when (status.phase) {
            Phase.STOPPED -> Strike.IDLE
            Phase.ONLINE -> Strike.GOOD
            Phase.FAILED -> Strike.CARMINE
            else -> Strike.WAIT
        }.let { ColorSlab(it, false) }
        for ((id, n) in listOf(
            R.id.count_online to status.counts.online,
            R.id.count_rooms to status.counts.rooms,
            R.id.count_matches to status.counts.matches,
        )) findViewById<TextView>(id).text = n.toString()
        showButtons()
    }

    /** A backup may run beside the server; the other two replace files it has open. */
    private fun showButtons() {
        val busy = DataTasks.busy
        val idle = isIdle(HostState.status)
        val data = DataTasks.data(this).exists
        toggle.isEnabled = HostState.status.phase != Phase.STOPPING && !(busy && idle)
        findViewById<View>(R.id.backup).isEnabled = !busy && data
        findViewById<View>(R.id.restore).isEnabled = !busy && idle
        findViewById<View>(R.id.delete).isEnabled = !busy && idle && data
        findViewById<View>(R.id.data_busy).visibility = if (busy) View.VISIBLE else View.GONE
        findViewById<View>(R.id.data_stop).visibility = if (idle) View.GONE else View.VISIBLE
    }

    private fun showData() {
        showButtons()
        when (val result = DataTasks.takeResult()) {
            null -> {}
            is DataResult.BackedUp -> tell(R.string.backup_done, getString(R.string.backup_done_body))
            is DataResult.Staged -> askRestore(result.info)
            is DataResult.Restored -> {
                name.setText(result.info.name)
                motd.setText(result.info.motd)
                saveNames(result.info.name, result.info.motd)
                result.info.color?.let { pickColor(ServerColor.of(it)) }
                result.info.rules?.let { FightRules.read(it).save(this) }
                showRules()
                tell(R.string.restore_done, getString(R.string.restore_done_body))
            }
            DataResult.Deleted -> tell(R.string.delete_done, getString(R.string.delete_done_body))
            is DataResult.Failed -> tell(R.string.data_failed, getString(problemText(result.kind)))
        }
    }

    private fun problemText(kind: ServerData.Kind?) = when (kind) {
        ServerData.Kind.EMPTY -> R.string.problem_empty
        ServerData.Kind.NOT_A_BACKUP -> R.string.problem_not_a_backup
        ServerData.Kind.DAMAGED -> R.string.problem_damaged
        ServerData.Kind.NEWER -> R.string.problem_newer
        ServerData.Kind.NO_SPACE -> R.string.problem_no_space
        ServerData.Kind.SERVER, null -> R.string.problem_other
    }

    private fun tell(title: Int, body: String) {
        AlertDialog.Builder(this).setTitle(title).setMessage(body).setPositiveButton(R.string.ok, null).show()
    }

    private fun chooseBackupFile() {
        val day = SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())
        val pick = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("application/zip")
            .putExtra(Intent.EXTRA_TITLE, "wugen-server-$day.zip")
        openPicker(pick, PICK_BACKUP)
    }

    private fun chooseRestoreFile() {
        // any type: some file managers do not know a downloaded ZIP is one
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
        openPicker(pick, PICK_RESTORE)
    }

    private fun openPicker(pick: Intent, request: Int) {
        try {
            startActivityForResult(pick, request)
        } catch (_: ActivityNotFoundException) {
            tell(R.string.data_failed, getString(R.string.problem_no_picker))
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val file = data?.data
        if (resultCode != RESULT_OK || file == null) return
        when (requestCode) {
            PICK_BACKUP -> DataTasks.backup(
                this, file,
                BackupInfo(
                    name.text.toString().trim(), motd.text.toString().trim(), color.id,
                    FightRules.load(this).write(), System.currentTimeMillis(),
                ),
            )
            PICK_RESTORE -> DataTasks.stage(this, file)
        }
    }

    private fun askRestore(info: BackupInfo) {
        val made = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(info.createdMillis))
        val body = if (DataTasks.data(this).exists) R.string.restore_ask_replace else R.string.restore_ask
        AlertDialog.Builder(this)
            .setTitle(R.string.restore_title)
            .setMessage(getString(body, info.name, made))
            .setPositiveButton(R.string.restore_go) { _, _ ->
                if (isIdle(HostState.status)) DataTasks.install(this, info)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** Nothing brings the accounts back, so a stray tap is not enough. */
    private fun askDelete() {
        val word = getString(R.string.delete_word)
        val typed = EditText(this).apply { hint = word }
        AlertDialog.Builder(this)
            .setTitle(R.string.delete_title)
            .setMessage(getString(R.string.delete_ask, word))
            .setView(typed)
            .setPositiveButton(R.string.delete_go) { _, _ ->
                if (!typed.text.toString().trim().equals(word, ignoreCase = true)) {
                    Toast.makeText(this, R.string.delete_not_typed, Toast.LENGTH_LONG).show()
                } else if (isIdle(HostState.status)) {
                    DataTasks.delete(this)
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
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
        const val PICK_BACKUP = 1
        const val PICK_RESTORE = 2
        const val GAME_PACKAGE = "io.github.wanderlanlima.wugen"
        const val GAME_APK =
            "https://github.com/WanderlanLima/Wugen-engine/releases/download/android-latest/wugen-android.apk"
    }
}
