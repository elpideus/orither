package dev.orither.ui

import android.content.Intent
import android.provider.Settings
import android.text.format.DateUtils
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.link.Peer
import kotlinx.coroutines.launch

/** How large a computer is drawn in a list. */
private val PICTURE = 40.dp

/** A linked computer in a list. [chosen] marks the one in use, where one of several is picked. */
@Composable
internal fun ComputerRow(computer: Peer, chosen: Boolean = false, enabled: Boolean = true, about: String = routeOf(computer), onClick: () -> Unit) {
    NavRow(
        computer.device.name,
        enabled = enabled,
        about = about,
        picture = { ComputerPicture(computer, PICTURE) },
        trailing = if (chosen) ({ Glyph(R.drawable.ic_check, tint = MaterialTheme.colorScheme.primary) }) else null,
        onClick = onClick,
    )
}

/**
 * Computers to send something to. [chosen] is the one a tap would mean. One that is away cannot take it, unless
 * [away] says what happens then.
 */
@Composable
internal fun ComputerChoice(computers: List<Peer>, chosen: String?, onPick: (Peer) -> Unit, away: String? = null) {
    Group {
        computers.forEach { computer ->
            row(computer.id) {
                val about = away.takeUnless { computer.online } ?: routeOf(computer)
                ComputerRow(computer, computer.id == chosen, enabled = computer.online || away != null, about = about) { onPick(computer) }
            }
        }
    }
}

/** The place of that choice until the computers are known: as many rows as there were computers [before]. */
@Composable
internal fun ComputersComing(before: Int) {
    if (before == 0) return
    Skeleton(stringResource(R.string.computers_coming)) {
        Group { repeat(before) { at -> row { RowBones(PICTURE, title = if (at % 2 == 0) 0.4f else 0.5f, about = 0.6f) } } }
    }
}

/** One computer: how it is connected, what is wrong if it is not, and the way to unlink it. */
@Composable
internal fun ComputerPage(computer: Peer, onBack: () -> Unit, onLook: () -> Unit, onAccess: () -> Unit) {
    val backend = LocalBackend.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val alone by backend.alone.collectAsState()
    var checking by remember(computer.id) { mutableStateOf(false) }
    // What a check found stays only while it can still be true.
    var found by remember(computer.id, computer.online, computer.route) { mutableStateOf<Finding?>(null) }
    var unlinking by rememberSaveable { mutableStateOf(false) }
    Page(computer.device.name, onBack = onBack) {
        section {
            ComputerHead(computer, onLook)
            Group {
                row {
                    NavRow(routeOf(computer), about = stringResource(if (!computer.online && connecting()) R.string.route_connecting_about else routeAbout(computer)), icon = routeIcon(computer), onClick = null)
                }
                row {
                    val spinner: @Composable () -> Unit = { CircularProgressIndicator(Modifier.size(24.dp)) }
                    NavRow(
                        stringResource(if (checking) R.string.checking else R.string.computer_check),
                        icon = R.drawable.ic_again,
                        trailing = spinner.takeIf { checking },
                    ) {
                        if (!checking) {
                            scope.launch {
                                checking = true
                                found = backend.diagnose(computer.id)
                                checking = false
                            }
                        }
                    }
                }
            }
            // All is not well then, however good the connection is.
            val fineBut = found == Finding.FINE && alone.lacksDeveloper
            found?.takeUnless { fineBut }?.let {
                val words = wordsFor(it)
                Notice(
                    stringResource(words.advice),
                    icon = words.icon,
                    title = stringResource(words.title),
                    action = stringResource(R.string.open_wifi).takeIf { words.wifi },
                    onAction = { context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS)) },
                )
            }
            if (found != null && alone.lacksDeveloper) LacksDeveloper(stringResource(if (fineBut) R.string.found_fine_but else R.string.developer_off))
        }
        section(beside = true) {
            Group {
                row {
                    NavRow(stringResource(R.string.access_title), icon = R.drawable.ic_tune, onClick = onAccess)
                }
                row {
                    val day = DateUtils.formatDateTime(context, computer.pairedAt * 1000, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR)
                    NavRow(stringResource(R.string.computer_since), about = day, icon = R.drawable.ic_info, onClick = null)
                }
            }
            PlainButton(stringResource(R.string.unlink), Modifier.fillMaxWidth(), MaterialTheme.colorScheme.error) { unlinking = true }
        }
    }
    if (unlinking) {
        AlertDialog(
            onDismissRequest = { unlinking = false },
            confirmButton = {
                PlainButton(stringResource(R.string.unlink), color = MaterialTheme.colorScheme.error) {
                    unlinking = false
                    backend.unlink(computer.id)
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { unlinking = false } },
            title = { Text(stringResource(R.string.unlink_title, computer.device.name)) },
            text = { Text(stringResource(R.string.unlink_about)) },
        )
    }
}

private fun routeAbout(computer: Peer): Int = when (computer.route.takeIf { computer.online }) {
    "cable" -> R.string.route_cable_about
    "local" -> R.string.route_wifi_about
    "nearby" -> R.string.route_bluetooth_about
    "internet" -> R.string.route_internet_about
    "relay" -> R.string.route_passed_on_about
    else -> if (computer.online) R.string.route_connected_about else R.string.home_away
}

/** What is so, what helps, and whether that is in the phone's Wi-Fi settings. */
private class FindingWords(@param:StringRes val title: Int, @param:StringRes val advice: Int, @param:DrawableRes val icon: Int, val wifi: Boolean = false)

private fun wordsFor(finding: Finding) = when (finding) {
    Finding.FINE -> FindingWords(R.string.found_fine, R.string.found_fine_about, R.drawable.ic_done)
    Finding.INDIRECT -> FindingWords(R.string.found_indirect, R.string.found_indirect_about, R.drawable.ic_info)
    Finding.KEPT_APART -> FindingWords(R.string.found_kept_apart, R.string.found_kept_apart_about, R.drawable.ic_info)
    Finding.NO_NETWORK -> FindingWords(R.string.found_no_network, R.string.found_no_network_do, R.drawable.ic_away, wifi = true)
    Finding.SIGN_IN -> FindingWords(R.string.found_sign_in, R.string.found_sign_in_do, R.drawable.ic_wifi, wifi = true)
    Finding.NO_INTERNET -> FindingWords(R.string.found_no_internet, R.string.found_no_internet_do, R.drawable.ic_away, wifi = true)
    Finding.NO_SERVERS -> FindingWords(R.string.found_no_servers, R.string.found_no_servers_do, R.drawable.ic_away)
    Finding.OLD_HERE -> FindingWords(R.string.found_versions, R.string.found_old_here_do, R.drawable.ic_info)
    Finding.OLD_THERE -> FindingWords(R.string.found_versions, R.string.found_old_there_do, R.drawable.ic_info)
    Finding.VERSIONS -> FindingWords(R.string.found_versions, R.string.found_versions_do, R.drawable.ic_info)
    Finding.NO_ANSWER -> FindingWords(R.string.found_no_answer, R.string.found_no_answer_do, R.drawable.ic_away)
    Finding.NOT_KNOWN -> FindingWords(R.string.found_not_known, R.string.found_not_known_do, R.drawable.ic_info)
}
