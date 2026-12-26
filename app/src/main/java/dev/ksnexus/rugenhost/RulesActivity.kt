package dev.ksnexus.rugenhost

import android.app.Activity
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.TextView

/** "Regras da luta": the official rules, the offline ones, or the host's own list. */
class RulesActivity : Activity() {
    private lateinit var rules: FightRules
    private lateinit var modes: Map<RulesMode, RadioButton>
    private lateinit var loose: RadioButton
    private lateinit var balanced: RadioButton
    private val boxes = mutableMapOf<FightRule, CheckBox>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_rules)
        rules = FightRules.load(this)
        modes = mapOf(
            RulesMode.OFFICIAL to findViewById<RadioButton>(R.id.mode_official),
            RulesMode.OFFLINE to findViewById<RadioButton>(R.id.mode_offline),
            RulesMode.CUSTOM to findViewById<RadioButton>(R.id.mode_custom),
        )
        for ((mode, button) in modes) button.setOnClickListener { change(rules.copy(mode = mode)) }
        loose = findViewById(R.id.balance_loose)
        balanced = findViewById(R.id.balance_balanced)
        loose.setOnClickListener { change(rules.copy(balanced = false)) }
        balanced.setOnClickListener { change(rules.copy(balanced = true)) }
        val list = findViewById<LinearLayout>(R.id.list)
        for (rule in FightRule.entries) addRow(list, rule)
        findViewById<Button>(R.id.all).setOnClickListener {
            change(rules.copy(custom = FightRule.entries.toSet()))
        }
        findViewById<Button>(R.id.none).setOnClickListener { change(rules.copy(custom = emptySet())) }
        findViewById<Button>(R.id.done).setOnClickListener { finish() }
        show()
    }

    private fun addRow(list: LinearLayout, rule: FightRule) {
        val box = CheckBox(this).apply {
            setText(rule.label)
            textSize = 16f
            // the list is rebuilt from what was saved, not from the views
            isSaveEnabled = false
            setOnClickListener { change(rules.with(rule, isChecked)) }
        }
        val note = TextView(this).apply {
            setText(rule.note)
            setPadding(dp(32), 0, 0, dp(12))
        }
        boxes[rule] = box
        list.addView(box)
        list.addView(note)
    }

    private fun change(next: FightRules) {
        rules = next
        rules.save(this)
        show()
    }

    private fun show() {
        for ((mode, button) in modes) button.isChecked = mode == rules.mode
        loose.isChecked = !rules.balanced
        balanced.isChecked = rules.balanced
        for ((rule, box) in boxes) box.isChecked = rule in rules.custom
        findViewById<View>(R.id.custom).visibility =
            if (rules.mode == RulesMode.CUSTOM) View.VISIBLE else View.GONE
    }

    private fun dp(n: Int) = (n * resources.displayMetrics.density).toInt()
}
