package dev.orither.stage

import android.graphics.Bitmap
import dev.orither.feature.devices.Chosen
import dev.orither.feature.devices.Form
import dev.orither.feature.devices.Known
import dev.orither.feature.devices.Looks
import dev.orither.feature.devices.Said
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/** What the computers of the [scenes] are. Nothing of it is kept. */
internal class FakeLooks : Looks {
    override val all = MutableStateFlow(computers.mapValues { (_, said) -> Known(said) })
    private val pictures = mutableMapOf<String, Bitmap>()

    override fun choose(computer: String, chosen: Chosen) = all.update { it + (computer to (it[computer] ?: Known()).copy(chosen = chosen)) }
    override fun keep(picture: Bitmap) = "${pictures.size}".also { pictures[it] = picture }
    override fun picture(name: String) = pictures[name]

    companion object {
        /** By the ids they have in [FakeBackend]: one of every form, and in "fleet" all of them. */
        val computers = mapOf(
            // Built by its owner: no maker says what it is.
            "a" to Said(form = Form.DESKTOP, system = "CachyOS", distribution = "cachyos"),
            "b" to Said("Lenovo", "ThinkPad T14 Gen 5", Form.LAPTOP, "Ubuntu 26.04", "ubuntu"),
            "c" to Said("Apple", "MacBook Air", Form.LAPTOP, "Fedora Asahi Remix 44", "fedora-asahi-remix"),
            "mini" to Said("Intel", "NUC 13 Pro", Form.MINI, "Debian 13", "debian"),
            "whole" to Said("HP", "Pavilion All-in-One 27", Form.ALL_IN_ONE, "Windows 11", "windows"),
            "surface" to Said("Microsoft", "Surface Pro 9", Form.TABLET, "Windows 11", "windows"),
            "machine" to Said("QEMU", "", Form.VIRTUAL, "Fedora Linux 44", "fedora"),
            // For the showcase: any computer, with nobody's sign on it.
            "studio" to Said(form = Form.DESKTOP),
            "laptop" to Said(form = Form.LAPTOP),
            "new" to Said("Framework", "Laptop 13", Form.LAPTOP, "Arch Linux", "arch"),
        )
    }
}
