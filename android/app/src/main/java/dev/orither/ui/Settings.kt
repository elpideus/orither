package dev.orither.ui

import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.provider.Settings
import androidx.annotation.RequiresApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import dev.orither.R
import dev.orither.feature.screen.HandoffTile
import dev.orither.link.Peer
import dev.orither.ui.guide.NOTICES
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private const val SOURCE = "https://github.com/elpideus/orither"

/** Where Settings leads. */
internal class SettingsWays(
    val computer: (Peer) -> Unit,
    val link: () -> Unit,
    val access: () -> Unit,
    val advanced: () -> Unit,
    val licences: () -> Unit,
)

@Composable
internal fun SettingsPage(ways: SettingsWays) {
    TabPage(stringResource(R.string.settings)) {
        section { ComputersGroup(ways) }
        section(beside = true) { PhoneGroup(ways) }
        section { AboutGroup(ways.licences) }
    }
}

@Composable
private fun ComputersGroup(ways: SettingsWays) {
    val computers by LocalBackend.current.computers.collectAsState()
    Group(stringResource(R.string.settings_computers)) {
        computers.forEach { computer -> row(computer.id) { ComputerRow(computer) { ways.computer(computer) } } }
        // Under the computers' pictures, and its words under their names.
        val plus: @Composable () -> Unit = { Box(Modifier.size(40.dp), Alignment.Center) { Glyph(R.drawable.ic_plus) } }
        row("another") { NavRow(stringResource(R.string.link_another), about = stringResource(R.string.link_another_about), picture = plus, onClick = ways.link) }
    }
}

@Composable
private fun PhoneGroup(ways: SettingsWays) {
    val context = LocalContext.current
    Group(stringResource(R.string.settings_phone)) {
        row { NavRow(stringResource(R.string.access_title), icon = R.drawable.ic_tune, onClick = ways.access) }
        row {
            val about = if (NOTICES in ownNeeds()) R.string.notices_off else R.string.settings_notices_about
            NavRow(stringResource(R.string.settings_notices), about = stringResource(about), icon = R.drawable.ic_bell) {
                context.startActivity(noticeSettings(context))
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) row { HandoffRow() }
        row {
            NavRow(stringResource(R.string.advanced), about = stringResource(R.string.advanced_about), icon = R.drawable.ic_settings, onClick = ways.advanced)
        }
    }
}

@Composable
private fun AboutGroup(onLicences: () -> Unit) {
    val context = LocalContext.current
    Group(stringResource(R.string.settings_about)) {
        row {
            val version = remember { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
            NavRow(stringResource(R.string.settings_version), about = version, icon = R.drawable.ic_info, onClick = null)
        }
        row {
            NavRow(stringResource(R.string.settings_source), about = stringResource(R.string.settings_source_about), icon = R.drawable.ic_heart) {
                context.startActivity(Intent(Intent.ACTION_VIEW, SOURCE.toUri()))
            }
        }
        row { NavRow(stringResource(R.string.licences), icon = R.drawable.ic_scale, onClick = onLicences) }
    }
}

private fun noticeSettings(context: Context) =
    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)

/** The Quick Settings button that moves the app in front to the computer: Android's own question adds it. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
@Composable
private fun HandoffRow() {
    val context = LocalContext.current
    var added by remember { mutableStateOf(HandoffTile.isAdded(context)) }
    val label = stringResource(R.string.handoff_tile)
    val add = {
        context.getSystemService(StatusBarManager::class.java).requestAddTileService(
            ComponentName(context, HandoffTile::class.java),
            label,
            Icon.createWithResource(context, R.drawable.ic_monitor_up),
            context.mainExecutor,
        ) { result ->
            if (result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED || result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) {
                HandoffTile.remember(context, true)
                added = true
            }
        }
    }
    NavRow(
        stringResource(R.string.handoff_title),
        about = stringResource(if (added) R.string.handoff_added else R.string.handoff_about),
        icon = R.drawable.ic_monitor_up,
        onClick = add.takeUnless { added },
    )
}

/** What needs the phone's debugging, in the words the phone's own pages use for it. */
@Composable
internal fun AdvancedPage(onBack: () -> Unit) {
    val backend = LocalBackend.current
    val context = LocalContext.current
    val alone by backend.alone.collectAsState()
    Page(stringResource(R.string.advanced), onBack = onBack) {
        section {
            Extras(alone)
            if (alone.lacksDeveloper) LacksDeveloper()
            if (alone.limitOff) {
                Notice(
                    stringResource(R.string.limit_about),
                    icon = R.drawable.ic_shield,
                    title = stringResource(R.string.limit_title),
                )
                QuietButton(stringResource(R.string.limit_keep)) { backend.keepLimit() }
            }
        }
        if (alone.supported && !alone.lacksDeveloper) {
            section(beside = true) { StartAlone(alone, setUp = { backend.setUpAlone(context) }, start = backend::startAlone) }
        }
    }
}

/** What the phone's debugging gives, and whether it runs. */
@Composable
private fun Extras(alone: Alone) {
    Group(stringResource(R.string.extras_title)) {
        row {
            val state = when {
                alone.lacksDeveloper -> null
                alone.running -> R.string.extras_running
                alone.comesBack -> R.string.extras_come_back
                else -> R.string.extras_need_cable
            }
            NavRow(
                stringResource(if (alone.running) R.string.extras_on else R.string.extras_off),
                about = listOfNotNull(
                    listOfNotNull(R.string.extras_about, state).map { stringResource(it) }.joinToString(" "),
                    // The notice below says that better.
                    alone.problem?.takeUnless { alone.lacksDeveloper }?.let { stringResource(it) },
                ).joinToString("\n\n"),
                icon = R.drawable.ic_restart,
                onClick = null,
            )
        }
    }
}

/** The phone's own way to start the extras, and the setup that leads to it. */
@Composable
private fun StartAlone(alone: Alone, setUp: () -> Unit, start: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Heading(stringResource(R.string.alone_title))
        Text(
            stringResource(if (alone.ready) R.string.alone_ready else R.string.alone_about),
            Modifier.padding(horizontal = 16.dp),
            style = MaterialTheme.typography.bodyLarge,
        )
        when {
            alone.working -> Notice(stringResource(R.string.alone_working))
            alone.ready -> if (!alone.running) QuietButton(stringResource(R.string.alone_start), onClick = start)
            else -> {
                Group {
                    listOf(R.string.alone_step_developer, R.string.alone_step_wireless, R.string.alone_step_pair, R.string.alone_step_code).forEachIndexed { index, step ->
                        row { NavRow(stringResource(step), number = index + 1, onClick = null) }
                    }
                }
                QuietButton(stringResource(if (alone.waiting) R.string.alone_open_again else R.string.alone_set_up), icon = R.drawable.ic_open_out, onClick = setUp)
            }
        }
    }
}

/** The licences that travel with the app: Orither's own, and those of what it is made with. */
@Composable
internal fun LicencesPage(onBack: () -> Unit, onOpen: (String) -> Unit) {
    val context = LocalContext.current
    val others = remember { context.assets.list("licenses").orEmpty().map { "licenses/$it" } }
    Page(stringResource(R.string.licences), onBack = onBack) {
        section {
            Group {
                row { NavRow(stringResource(R.string.app_name), about = stringResource(R.string.licences_own)) { onOpen("LICENSE") } }
                row { NavRow(stringResource(R.string.licences_others), about = stringResource(R.string.licences_others_about)) { onOpen("NOTICE") } }
            }
        }
        section(beside = true) {
            Group { others.forEach { path -> row { NavRow(path.substringAfter('/').removeSuffix(".txt")) { onOpen(path) } } } }
        }
    }
}

@Composable
internal fun LicencePage(path: String, onBack: () -> Unit) {
    val context = LocalContext.current
    val text by produceState("", path) {
        value = withContext(Dispatchers.IO) { context.assets.open(path).bufferedReader().use { it.readText() } }
    }
    Page(null, onBack = onBack) {
        // By paragraph, so that a screen reader and a wrong tap have less than the whole at once.
        section { text.split("\n\n").forEach { Text(it.trimEnd(), Modifier.padding(horizontal = 8.dp), style = MaterialTheme.typography.bodySmall) } }
    }
}
