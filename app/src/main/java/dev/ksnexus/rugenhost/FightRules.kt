package dev.ksnexus.rugenhost

import android.content.Context

/**
 * A mechanic the fights can have. The server sends its [id] to the game
 * (`RUGEN_FIGHT_RULES`), which holds the same list (`fightrules.rs`): a name it
 * does not know keeps the player out, so a new one needs a new game first.
 */
enum class FightRule(val label: Int, val note: Int, val offline: Boolean = true) {
    DIZZY(R.string.rule_dizzy, R.string.rule_dizzy_note),
    GUARD_BREAK(R.string.rule_guard_break, R.string.rule_guard_break_note),
    JUST_DEFEND(R.string.rule_just_defend, R.string.rule_just_defend_note),
    BURST(R.string.rule_burst, R.string.rule_burst_note),
    CLASH(R.string.rule_clash, R.string.rule_clash_note),
    WALL_HIT(R.string.rule_wall_hit, R.string.rule_wall_hit_note),
    CRITICAL(R.string.rule_critical, R.string.rule_critical_note),
    DASH_CANCEL(R.string.rule_dash_cancel, R.string.rule_dash_cancel_note),
    ROMAN_CANCEL(R.string.rule_roman_cancel, R.string.rule_roman_cancel_note),
    HEAT_DRIVE(R.string.rule_heat_drive, R.string.rule_heat_drive_note),
    FURY(R.string.rule_fury, R.string.rule_fury_note),
    DRAMATIC_ZOOM(R.string.rule_dramatic_zoom, R.string.rule_dramatic_zoom_note),
    DUEL(R.string.rule_duel, R.string.rule_duel_note),
    PARRY(R.string.rule_parry, R.string.rule_parry_note),
    THROW_ESCAPE(R.string.rule_throw_escape, R.string.rule_throw_escape_note),
    LIMBS(R.string.rule_limbs, R.string.rule_limbs_note),
    POWER_BREAK(R.string.rule_power_break, R.string.rule_power_break_note),
    SHADOW(R.string.rule_shadow, R.string.rule_shadow_note),
    ITEMS(R.string.rule_items, R.string.rule_items_note),
    META(R.string.rule_meta, R.string.rule_meta_note),
    SEASONS(R.string.rule_seasons, R.string.rule_seasons_note),
    CHAIN_LIMIT(R.string.rule_chain_limit, R.string.rule_chain_limit_note),
    CHAIN_BEAT(R.string.rule_chain_beat, R.string.rule_chain_beat_note),
    REVERSE_BEAT(R.string.rule_reverse_beat, R.string.rule_reverse_beat_note),
    CHAIN_LINK(R.string.rule_chain_link, R.string.rule_chain_link_note),
    WILD_COUNTER(R.string.rule_wild_counter, R.string.rule_wild_counter_note),
    RECOVERY(R.string.rule_recovery, R.string.rule_recovery_note),
    SUPER_CANCEL(R.string.rule_super_cancel, R.string.rule_super_cancel_note),
    RUSH_CHAIN(R.string.rule_rush_chain, R.string.rule_rush_chain_note),
    LETHAL_HIT(R.string.rule_lethal_hit, R.string.rule_lethal_hit_note),
    DRAMATIC_DODGE(R.string.rule_dramatic_dodge, R.string.rule_dramatic_dodge_note),
    BREAK_SYSTEM(R.string.rule_break_system, R.string.rule_break_system_note),
    CRITICAL_BLOW(R.string.rule_critical_blow, R.string.rule_critical_blow_note),
    AIR_JUMPS(R.string.rule_air_jumps, R.string.rule_air_jumps_note, offline = false),
    AIR_DASH(R.string.rule_air_dash, R.string.rule_air_dash_note, offline = false),
    FAST_FALL(R.string.rule_fast_fall, R.string.rule_fast_fall_note, offline = false);

    val id = name.lowercase()
}

enum class RulesMode(val label: Int) {
    OFFICIAL(R.string.rules_official),
    OFFLINE(R.string.rules_offline),
    CUSTOM(R.string.rules_custom),
}

/** How fighters come to a fight, by the names the game knows (`fightrules.rs`). */
enum class Balance(val id: String, val label: Int) {
    /** As their authors made them; the analysis blocks nobody. */
    FREE("free", R.string.balance_free),

    /** The official server's limits: what they block plays as an adjusted copy. */
    OFFICIAL("official", R.string.balance_official),

    /** Every fighter as a copy cut down to common limits. */
    BALANCED("balanced", R.string.balance_balanced),
}

/**
 * A limit of the balanced copies. The game takes `hit_300`, or `hit_off`; one
 * at its [usual] value is not sent. [range] is what the game accepts.
 */
enum class Limit(
    val label: Int,
    val note: Int,
    val usual: Int,
    val range: IntRange,
    val step: Int,
) {
    HIT(R.string.limit_hit, R.string.limit_hit_note, 350, 100..1000, 50),
    COMBO(R.string.limit_combo, R.string.limit_combo_note, 250, 100..1000, 50),
    SCENE(R.string.limit_scene, R.string.limit_scene_note, 450, 150..1000, 50),

    /** In ticks, 60 a second. */
    STOP(R.string.limit_stop, R.string.limit_stop_note, 180, 30..900, 30);

    val id = name.lowercase()

    fun shown(context: Context, value: Int): String =
        if (this == STOP) {
            context.getString(R.string.limit_seconds, (value / 60.0).toString().removeSuffix(".0").replace('.', ','))
        } else {
            value.toString()
        }
}

/** A limit as the host left it. The value stays while it is [on] or not. */
data class LimitSet(val value: Int, val on: Boolean = true)

/** What the host chose; the list is kept while another mode is on. */
data class FightRules(
    val mode: RulesMode,
    val custom: Set<FightRule>,
    val balance: Balance = Balance.FREE,
    /** Fighters that are not of the game's catalogue may play too. */
    val anyFighter: Boolean = true,
    /** Only those the host changed. */
    val limits: Map<Limit, LimitSet> = emptyMap(),
    /** Not a name the game knows: the server gets it apart (`RUGEN_RANKED_LIFE`). */
    val rankedLife: Int = LIFE,
) {
    /** The mechanics to play with; none: the official rules. */
    val active: Set<FightRule>
        get() = when (mode) {
            RulesMode.OFFICIAL -> emptySet()
            RulesMode.OFFLINE -> FightRule.entries.filter { it.offline }.toSet()
            RulesMode.CUSTOM -> custom
        }

    /** As `RUGEN_FIGHT_RULES` takes them. */
    val names: String
        get() = (active.map { it.id } + balance.id + fighters(balance == Balance.BALANCED)).joinToString(",")

    fun limit(l: Limit) = limits[l] ?: LimitSet(l.usual)

    fun with(l: Limit, set: LimitSet) =
        copy(limits = if (set == LimitSet(l.usual)) limits - l else limits + (l to set))

    private fun fighters(withLimits: Boolean): List<String> =
        listOfNotNull(CATALOG.takeIf { !anyFighter }) +
            limits.filter { withLimits }.map { (l, set) -> l.id + "_" + if (set.on) set.value else "off" }

    fun with(rule: FightRule, on: Boolean): FightRules {
        val next = custom.toMutableSet()
        if (on) next += rule else next -= rule
        // the Critical Blow only exists on a rival the Break System broke
        if (on && rule == FightRule.CRITICAL_BLOW) next += FightRule.BREAK_SYSTEM
        if (!on && rule == FightRule.BREAK_SYSTEM) next -= FightRule.CRITICAL_BLOW
        return copy(custom = next)
    }

    fun title(context: Context): String {
        val rules = if (mode == RulesMode.CUSTOM) {
            context.getString(R.string.rules_custom_count, custom.size)
        } else {
            context.getString(mode.label)
        }
        val text = context.getString(R.string.rules_with_balance, context.getString(balance.label), rules)
        return if (anyFighter) text else context.getString(R.string.rules_with_catalog, text)
    }

    /**
     * One line for the settings and for a backup: `custom:parry,fury`, with
     * [balance] and the rest about the fighters at the end of the list (an
     * older app passes over them). A limit that is off keeps its value too:
     * `hit_300,hit_off`.
     */
    fun write() = mode.name.lowercase() + ":" +
        (custom.map { it.id } + balance.id + listOfNotNull(CATALOG.takeIf { !anyFighter }) +
            listOfNotNull("$LIFE_ID$rankedLife".takeIf { rankedLife != LIFE }) +
            limits.flatMap { (l, set) -> listOfNotNull("${l.id}_${set.value}", "${l.id}_off".takeIf { !set.on }) })
            .joinToString(",")

    fun save(context: Context) {
        prefs(context).edit().putString("rules", write()).apply()
    }

    companion object {
        private const val CATALOG = "catalog"
        private const val LIFE_ID = "life_"
        const val LIFE = 1000
        const val LIFE_STEP = 500
        val LIVES = 1000..10000

        private fun limitsIn(ids: List<String>): Map<Limit, LimitSet> =
            Limit.entries.mapNotNull { l ->
                val value = ids.firstNotNullOfOrNull { id ->
                    id.takeIf { it.startsWith(l.id + "_") }?.substringAfter("_")?.toIntOrNull()?.takeIf { it in l.range }
                 }
                val set = LimitSet(value ?: l.usual, "${l.id}_off" !in ids)
                (l to set).takeIf { set != LimitSet(l.usual) }
            }.toMap()

        fun read(text: String?): FightRules {
            val (mode, list) = (text ?: "").split(":", limit = 2).let { it[0] to it.getOrElse(1) { "" } }
            val ids = list.split(",")
            return FightRules(
                RulesMode.entries.find { it.name.lowercase() == mode } ?: RulesMode.OFFICIAL,
                FightRule.entries.filter { it.id in ids }.toSet(),
                // none: written by an older app, where it meant the originals
                Balance.entries.find { it.id in ids } ?: Balance.FREE,
                CATALOG !in ids,
                limitsIn(ids),
                ids.firstNotNullOfOrNull { id ->
                    id.takeIf { it.startsWith(LIFE_ID) }?.removePrefix(LIFE_ID)?.toIntOrNull()?.takeIf { it in LIVES }
                } ?: LIFE,
            )
        }

        fun load(context: Context) = read(prefs(context).getString("rules", null))

        private fun prefs(context: Context) = context.getSharedPreferences("rules", Context.MODE_PRIVATE)
    }
}
