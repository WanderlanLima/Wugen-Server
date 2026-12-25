package dev.ksnexus.rugenhost

/**
 * The colours a server can wear in the game, sent by `id` (`RUGEN_COLOR`). The
 * game holds the same list (`server_color`), and so does the invite page. Red
 * is not here: it is the official server's.
 */
enum class ServerColor(val id: String, val rgb: Int, val label: Int) {
    BLUE("blue", 0x2F6FDE, R.string.color_blue),
    CYAN("cyan", 0x1FA3B8, R.string.color_cyan),
    GREEN("green", 0x2E9E5B, R.string.color_green),
    YELLOW("yellow", 0xE0B020, R.string.color_yellow),
    PURPLE("purple", 0x8A4FD0, R.string.color_purple),
    PINK("pink", 0xE07AC0, R.string.color_pink),
    BROWN("brown", 0x8C6239, R.string.color_brown),
    GRAY("gray", 0x7A7F87, R.string.color_gray);

    companion object {
        fun of(id: String?) = entries.find { it.id == id } ?: BLUE
    }
}
