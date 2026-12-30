package dev.ksnexus.rugenhost

import android.app.Activity
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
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
    private lateinit var balances: Map<Balance, RadioButton>
    private lateinit var anyFighter: CheckBox
    private val boxes = mutableMapOf<FightRule, CheckBox>()
    private val limits = mutableMapOf<Limit, LimitRow>()

    private class LimitRow(val box: CheckBox, val less: Button, val value: TextView, val more: Button)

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
        balances = mapOf(
            Balance.FREE to findViewById<RadioButton>(R.id.balance_free),
            Balance.OFFICIAL to findViewById<RadioButton>(R.id.balance_official),
            Balance.BALANCED to findViewById<RadioButton>(R.id.balance_balanced),
        )
        for ((balance, button) in balances) button.setOnClickListener { change(rules.copy(balance = balance)) }
        anyFighter = findViewById(R.id.any_fighter)
        anyFighter.setOnClickListener { change(rules.copy(anyFighter = anyFighter.isChecked)) }
        val limitList = findViewById<LinearLayout>(R.id.limit_list)
        for (limit in Limit.entries) addLimit(limitList, limit)
        for ((id, by) in listOf(R.id.life_less to -FightRules.LIFE_STEP, R.id.life_more to FightRules.LIFE_STEP)) {
            findViewById<Button>(id).setOnClickListener {
                val life = (rules.rankedLife + by).coerceIn(FightRules.LIVES.first, FightRules.LIVES.last)
                change(rules.copy(rankedLife = life))
            }
        }
        findViewById<Button>(R.id.limits_usual).setOnClickListener { change(rules.copy(limits = emptyMap())) }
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
        val box = CheckBox(this, null, 0, R.style.Check).apply {
            setText(rule.label)
            setOnClickListener { change(rules.with(rule, isChecked)) }
        }
        val note = TextView(this, null, 0, R.style.Note).apply {
            setText(rule.note)
            setPadding(dp(42), 0, 0, dp(12))
        }
        boxes[rule] = box
        list.addView(box)
        list.addView(note)
    }

    private fun addLimit(list: LinearLayout, limit: Limit) {
        fun step(by: Int) {
            val set = rules.limit(limit)
            val value = (set.value + by).coerceIn(limit.range.first, limit.range.last)
            change(rules.with(limit, set.copy(value = value)))
        }
        val box = CheckBox(this, null, 0, R.style.Check).apply {
            setText(limit.label)
            setOnClickListener { change(rules.with(limit, rules.limit(limit).copy(on = isChecked))) }
        }
        val note = TextView(this, null, 0, R.style.Note).apply {
            setText(limit.note)
            setPadding(dp(42), 0, 0, dp(8))
        }
        val less = Button(this, null, 0, R.style.Slab).apply {
            text = "−"
            contentDescription = getString(R.string.limit_less, getString(limit.label))
            setOnClickListener { step(-limit.step) }
        }
        val more = Button(this, null, 0, R.style.Slab).apply {
            text = "+"
            contentDescription = getString(R.string.limit_more, getString(limit.label))
            setOnClickListener { step(limit.step) }
        }
        val value = TextView(this).apply {
            typeface = resources.getFont(R.font.montserrat_black_italic)
            setTextColor(Strike.PAPER)
            maxLines = 1
            // "sem limite" and big letters shrink to fit between the buttons
            setAutoSizeTextTypeUniformWithConfiguration(10, 22, 1, TypedValue.COMPLEX_UNIT_SP)
            gravity = Gravity.CENTER
        }
        val row = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), 0, 0, dp(16))
            val wrap = LinearLayout.LayoutParams.WRAP_CONTENT
            addView(less, LinearLayout.LayoutParams(dp(72), wrap))
            addView(value, LinearLayout.LayoutParams(0, dp(52), 1f))
            addView(more, LinearLayout.LayoutParams(dp(72), wrap))
        }
        limits[limit] = LimitRow(box, less, value, more)
        list.addView(box)
        list.addView(note)
        list.addView(row)
    }

    private fun change(next: FightRules) {
        rules = next
        rules.save(this)
        show()
    }

    private fun show() {
        for ((mode, button) in modes) button.isChecked = mode == rules.mode
        for ((balance, button) in balances) button.isChecked = balance == rules.balance
        anyFighter.isChecked = rules.anyFighter
        findViewById<TextView>(R.id.life_value).text = rules.rankedLife.toString()
        findViewById<View>(R.id.life_less).isEnabled = rules.rankedLife > FightRules.LIVES.first
        findViewById<View>(R.id.life_more).isEnabled = rules.rankedLife < FightRules.LIVES.last
        for ((limit, row) in limits) {
            val set = rules.limit(limit)
            row.box.isChecked = set.on
            row.value.text = if (set.on) limit.shown(this, set.value) else getString(R.string.limit_none)
            row.less.isEnabled = set.on && set.value > limit.range.first
            row.more.isEnabled = set.on && set.value < limit.range.last
        }
        findViewById<View>(R.id.limits).visibility =
            if (rules.balance == Balance.BALANCED) View.VISIBLE else View.GONE
        for ((rule, box) in boxes) box.isChecked = rule in rules.custom
        findViewById<View>(R.id.custom).visibility =
            if (rules.mode == RulesMode.CUSTOM) View.VISIBLE else View.GONE
    }

    private fun dp(n: Int) = (n * resources.displayMetrics.density).toInt()
}
