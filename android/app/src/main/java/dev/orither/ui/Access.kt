package dev.orither.ui

import android.content.Intent
import android.provider.Settings
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.orither.R
import dev.orither.feature.access.Item
import dev.orither.feature.access.Need
import dev.orither.feature.access.State
import dev.orither.feature.access.What
import dev.orither.link.Peer
import dev.orither.ui.guide.Brand
import dev.orither.ui.guide.LocalBrand
import dev.orither.ui.guide.buildNumberRows
import dev.orither.ui.guide.openFirst

/** Each thing a computer can use on this phone, with its state in a word and a switch. */
@Composable
internal fun AccessPage(onBack: (() -> Unit)?, onThing: (Thing) -> Unit, onAdvanced: () -> Unit, onTurnOn: (Thing) -> Unit) {
    val backend = LocalBackend.current
    val access by backend.access.collectAsState()
    LifecycleResumeEffect(Unit) {
        backend.lookAgain()
        onPauseOrDispose {}
    }
    Page(stringResource(R.string.access_title), onBack = onBack) {
        section { ThingGroup(R.string.access_seen, Thing.seen, access, onThing, onTurnOn) }
        section(beside = true) { ThingGroup(R.string.access_used, Thing.used, access, onThing, onTurnOn) }
        section {
            Group {
                row {
                    val standing = access.standing(Thing.CONNECTED)
                    NavRow(stringResource(Thing.CONNECTED.title), about = stringResource(standing.word), icon = Thing.CONNECTED.icon) {
                        if (standing.works) onThing(Thing.CONNECTED) else onTurnOn(Thing.CONNECTED)
                    }
                }
                row {
                    NavRow(stringResource(R.string.advanced), about = stringResource(R.string.advanced_about), icon = R.drawable.ic_settings, onClick = onAdvanced)
                }
            }
            Text(
                stringResource(R.string.access_every_computer),
                Modifier.padding(horizontal = 16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

@Composable
private fun ThingGroup(@StringRes heading: Int, things: List<Thing>, access: List<Item>, onThing: (Thing) -> Unit, onTurnOn: (Thing) -> Unit) {
    val backend = LocalBackend.current
    Group(stringResource(heading)) {
        things.forEach { thing ->
            val standing = access.standing(thing)
            row {
                val title = stringResource(thing.title)
                val word = stringResource(standing.word)
                if (standing.switches) {
                    SwitchRow(title, word, standing.works, thing.icon, onOpen = { onThing(thing) }) { on ->
                        thing.whats.forEach { backend.allow(it, on) }
                        // What is left to do after its own switch is for the guide.
                        if (on && access.needs(thing).isNotEmpty()) onTurnOn(thing)
                    }
                } else {
                    NavRow(title, about = word, icon = thing.icon) { onThing(thing) }
                }
            }
        }
    }
}

/** One [thing]: what it is for, its switch, how it works on this phone now, and what is missing. */
@Composable
internal fun ThingPage(thing: Thing, onBack: (() -> Unit)?, onTurnOn: () -> Unit) {
    val backend = LocalBackend.current
    val access by backend.access.collectAsState()
    val standing = access.standing(thing)
    val needs = access.needs(thing)
    Page(stringResource(thing.title), onBack = onBack) {
        section {
            Text(
                stringResource(thing.about),
                Modifier.padding(horizontal = 8.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
            if (thing.switchable && standing.switches) {
                MainSwitch(standing.works) { on ->
                    thing.whats.forEach { backend.allow(it, on) }
                    if (on && needs.isNotEmpty()) onTurnOn()
                }
            }
        }
        section(beside = true) {
            Missing(thing, access, onTurnOn)
            if (standing.works) {
                val computers by backend.computers.collectAsState()
                if (thing == Thing.CLIPBOARD) SharedWith(computers)
                StoppedUses(computers, thing.whats)
                Limits(access.limits(thing))
            }
        }
    }
}

/** What keeps [thing] from working, and what helps. */
@Composable
private fun Missing(thing: Thing, access: List<Item>, onTurnOn: () -> Unit) {
    val context = LocalContext.current
    val alone by LocalBackend.current.alone.collectAsState()
    val standing = access.standing(thing)
    val lacksDeveloper = alone.lacksDeveloper && access.wantsHelper(thing)
    if (lacksDeveloper) LacksDeveloper()
    when (standing) {
        Standing.OFF -> Notice(stringResource(R.string.thing_needs), action = stringResource(R.string.turn_on), onAction = onTurnOn)
        Standing.FULL_APP -> Notice(stringResource(R.string.full_app_about))
        Standing.NEVER -> Notice(stringResource(R.string.thing_never))
        Standing.TURNED_OFF -> TurnedOff { context.startActivity(appDetails(context.packageName)) }
        Standing.PARTLY -> when {
            access.needs(thing).any { it != Need.DEVELOPER || !lacksDeveloper } -> Notice(stringResource(R.string.thing_partly), action = stringResource(R.string.turn_on), onAction = onTurnOn)
            // Staying connected is not what waits for the helper, and has its own words for it below.
            thing.switchable -> Group {
                if (access.waitsForWifi(alone)) row { AllowWifi() }
                access.starter(alone)?.let { row { StarterRow(it) } }
            }
        }
        // A switch above says it already. A page without one would say nothing at all.
        Standing.ON, Standing.ASKS -> if (!thing.switchable) Notice(stringResource(R.string.thing_on), icon = R.drawable.ic_check)
    }
    if (thing == Thing.CONNECTED && standing.works && access.restartsByCable()) {
        Notice(stringResource(R.string.restarts_by_cable), icon = R.drawable.ic_cable)
        // Android 10 has no such way at all.
        if (LocalBrand.current == Brand.XIAOMI && access.any { it.id == What.RESTARTS && it.state != State.NEVER }) {
            Notice(stringResource(R.string.restarts_xiaomi), title = stringResource(R.string.restarts_xiaomi_title))
        }
    }
}

/** A switch for each computer. With one linked, the page's own says it all, unless the clipboard is kept from that one. */
@Composable
private fun SharedWith(computers: List<Peer>) {
    val backend = LocalBackend.current
    val keptFrom by backend.clipboardKeptFrom.collectAsState()
    if (computers.size < 2 && computers.none { it.id in keptFrom }) return
    Group(stringResource(R.string.clip_shared_with)) {
        computers.forEach { computer ->
            row(computer.id) {
                SwitchRow(computer.device.name, computer.id !in keptFrom, { ComputerPicture(computer, 40.dp) }) { backend.shareClipboard(computer.id, it) }
            }
        }
    }
}

/** Developer options are off, so the helper cannot run: what that means, and the way to turn them on. */
@Composable
internal fun LacksDeveloper(title: String = stringResource(R.string.developer_off)) {
    val backend = LocalBackend.current
    val context = LocalContext.current
    val brand = LocalBrand.current
    val rows = buildNumberRows(brand)
    Notice(
        listOf(stringResource(R.string.developer_off_about), rows.tap, stringResource(R.string.developer_debugging)).joinToString(" "),
        icon = R.drawable.ic_warning,
        title = title,
        action = stringResource(R.string.open_page, rows.about),
        onAction = { context.openFirst(backend.pages(Need.DEVELOPER)) },
    )
}

/** The helper starts on this Wi-Fi once the person says so: a tap has Android ask. */
@Composable
internal fun AllowWifi() {
    val backend = LocalBackend.current
    val checking by backend.checkingNetwork.collectAsState()
    ActionRow(
        stringResource(R.string.wifi_allow),
        if (checking) stringResource(R.string.checking) else stringResource(R.string.wifi_allow_about, stringResource(R.string.word_always_here)),
        R.drawable.ic_wifi,
        stringResource(if (checking) R.string.ask_again else R.string.wifi_ask),
        main = !checking,
        onAction = backend::allowHere,
    )
}

/** What brings back whatever waits for the helper. */
@Composable
internal fun StarterRow(starter: Starter) = NavRow(stringResource(starter.words), icon = starter.icon, onClick = null)

@Composable
private fun TurnedOff(openDetails: () -> Unit) {
    Notice(stringResource(R.string.thing_turned_off))
    Group {
        row {
            NavRow(
                stringResource(R.string.thing_remove_permission),
                about = stringResource(R.string.thing_remove_permission_about),
                icon = R.drawable.ic_open_out,
                onClick = openDetails,
            )
        }
    }
}

@Composable
private fun Limits(limits: List<String>) {
    val words = limits.mapNotNull(::limitWords)
    if (words.isEmpty()) return
    Group(stringResource(R.string.thing_good_to_know)) {
        words.forEach { word -> row { NavRow(stringResource(word), onClick = null) } }
    }
}

/** The one switch of a page, large, as Android's own pages for one thing have it. */
@Composable
private fun MainSwitch(on: Boolean, onSwitch: (Boolean) -> Unit) {
    Surface(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onSwitch),
        MaterialTheme.shapes.large,
        MaterialTheme.colorScheme.card,
        border = hairline(),
    ) {
        Row(Modifier.heightIn(min = 72.dp).padding(horizontal = 24.dp, vertical = 16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Text(stringResource(R.string.thing_allow), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            Switch(on, null)
        }
    }
}

/** Orither's page in the phone's list of apps, which has every permission. */
internal fun appDetails(packageName: String) = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri())
