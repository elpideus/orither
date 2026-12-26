package dev.orither.ui

import androidx.annotation.DrawableRes
import dev.orither.R
import dev.orither.feature.devices.Form
import dev.orither.feature.devices.Look

/** The makers of computers people know. [mark] is their sign, where there is one that is free to use (NOTICE). */
internal class Maker(val name: String, @param:DrawableRes val mark: Int? = null, vararg val also: String)

internal val makers = listOf(
    Maker("Acer", R.drawable.mark_acer),
    Maker("Alienware", R.drawable.mark_alienware),
    Maker("Apple", R.drawable.mark_apple),
    Maker("ASRock"),
    Maker("ASUS", R.drawable.mark_asus),
    Maker("Beelink"),
    Maker("Dell", R.drawable.mark_dell),
    Maker("Dynabook"),
    Maker("Framework", R.drawable.mark_framework),
    Maker("Fujitsu", R.drawable.mark_fujitsu),
    Maker("Gigabyte"),
    Maker("Google", R.drawable.mark_google),
    Maker("Honor", R.drawable.mark_honor),
    Maker("HP", R.drawable.mark_hp, "Hewlett-Packard"),
    Maker("Huawei", R.drawable.mark_huawei),
    Maker("Intel", R.drawable.mark_intel),
    Maker("Lenovo", R.drawable.mark_lenovo, "ThinkPad"),
    Maker("LG", R.drawable.mark_lg),
    Maker("Medion"),
    Maker("Microsoft"),
    Maker("Minisforum"),
    Maker("MSI", R.drawable.mark_msi),
    Maker("Panasonic", R.drawable.mark_panasonic),
    Maker("Raspberry Pi", R.drawable.mark_raspberrypi),
    Maker("Razer", R.drawable.mark_razer),
    Maker("Samsung", R.drawable.mark_samsung),
    Maker("Schenker"),
    Maker("Slimbook"),
    Maker("Sony", R.drawable.mark_sony),
    Maker("System76", R.drawable.mark_system76),
    Maker("Toshiba", R.drawable.mark_toshiba),
    Maker("TUXEDO", R.drawable.mark_tuxedocomputers, "TUXEDO Computers"),
    Maker("Valve", R.drawable.mark_steamdeck, "Steam"),
    Maker("Xiaomi", R.drawable.mark_xiaomi),
)

/** What virtual machines run in. Nobody chooses one of these. */
private val hosts = mapOf("QEMU" to R.drawable.mark_qemu, "VirtualBox" to R.drawable.mark_virtualbox, "VMware" to R.drawable.mark_vmware)

/** The systems' marks, by the id each has in its `os-release`. */
private val systems = mapOf(
    "arch" to R.drawable.mark_archlinux,
    "cachyos" to R.drawable.mark_cachyos,
    "ubuntu" to R.drawable.mark_ubuntu,
    "debian" to R.drawable.mark_debian,
    "linuxmint" to R.drawable.mark_linuxmint,
    "opensuse" to R.drawable.mark_opensuse,
    "sles" to R.drawable.mark_suse,
    "sled" to R.drawable.mark_suse,
    "manjaro" to R.drawable.mark_manjaro,
    "pop" to R.drawable.mark_popos,
    "elementary" to R.drawable.mark_elementary,
    "zorin" to R.drawable.mark_zorin,
    "kali" to R.drawable.mark_kalilinux,
    "endeavouros" to R.drawable.mark_endeavouros,
    "almalinux" to R.drawable.mark_almalinux,
    "rhel" to R.drawable.mark_redhat,
    "void" to R.drawable.mark_voidlinux,
    "alpine" to R.drawable.mark_alpinelinux,
    "artix" to R.drawable.mark_artixlinux,
    "solus" to R.drawable.mark_solus,
    "deepin" to R.drawable.mark_deepin,
    "fedora-asahi-remix" to R.drawable.mark_asahilinux,
    "centos" to R.drawable.mark_centos,
    "slackware" to R.drawable.mark_slackware,
    "neon" to R.drawable.mark_kdeneon,
    "nobara" to R.drawable.mark_nobaralinux,
    "chromeos" to R.drawable.mark_googlechrome,
)

internal fun makerOf(name: String): Maker? =
    name.trim().let { wanted -> makers.firstOrNull { maker -> maker.name.equals(wanted, true) || maker.also.any { it.equals(wanted, true) } } }

/** The makers whose name begins with what was typed, then those that have it elsewhere. */
internal fun makersLike(typed: String): List<Maker> = typed.trim().let { wanted ->
    makers.filter { it.name.contains(wanted, true) }.sortedBy { !it.name.startsWith(wanted, true) }
}

/** The sign of a system: its own, or for a Linux without one the penguin. None for Windows, whose maker allows nobody's. */
@DrawableRes
internal fun systemMark(distribution: String): Int? = when {
    distribution.isEmpty() || distribution == "windows" -> null
    else -> systems[distribution] ?: systems.entries.firstOrNull { (id, _) -> distribution.startsWith("$id-") }?.value ?: R.drawable.mark_linux
}

/** What stands on a computer's screen: its maker's sign, or its system's, which on a virtual machine says more. */
@DrawableRes
internal fun markOf(look: Look): Int? {
    val maker = makerOf(look.maker)?.mark ?: hosts.entries.firstOrNull { (name, _) -> name.equals(look.maker, true) }?.value
    val system = systemMark(look.distribution)
    return if (look.form == Form.VIRTUAL) system ?: maker else maker ?: system
}
