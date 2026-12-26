package dev.orither.ui.guide

import android.Manifest
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import dev.orither.R
import dev.orither.feature.access.Need

/** What one step says: what the person gets, what to do, and the longer way for whoever comes back without it. */
internal class StepWords(
    val title: String,
    val gain: String,
    /** What to do on the page that opens, in a line or two. */
    val hints: List<String>,
    val action: String,
    /** The same, one move at a time. */
    val moves: List<String>,
)

@Composable
internal fun wordsFor(step: Step, needs: List<String>, brand: Brand): StepWords {
    val words = LocalPhoneWords.current
    val app = stringResource(R.string.app_name)
    return when (step) {
        Step.CONTROL -> StepWords(
            title = stringResource(R.string.step_control),
            gain = stringResource(R.string.step_control_gain),
            hints = listOf(stringResource(R.string.step_control_find, words.downloadedApps, app), stringResource(R.string.hint_turn_on, words.useOrither)),
            action = stringResource(R.string.open_settings),
            moves = listOfNotNull(
                stringResource(R.string.move_find, words.downloadedApps),
                stringResource(R.string.move_tap, app),
                stringResource(R.string.move_turn_on, words.useOrither),
                stringResource(if (brand == Brand.XIAOMI) R.string.move_wait_warning else R.string.move_allow, words.allow),
                stringResource(R.string.move_not_in_a_call),
            ),
        )
        Step.AWAKE -> {
            val (title, gain) = when {
                Need.BATTERY in needs -> R.string.step_awake to R.string.step_awake_gain
                NOTICES in needs -> R.string.step_notices to R.string.step_notices_gain
                else -> R.string.step_bluetooth to R.string.step_bluetooth_gain
            }
            StepWords(
                title = stringResource(title),
                gain = stringResource(gain),
                hints = listOf(stringResource(if (needs.size > 1) R.string.hint_allow_each else R.string.hint_allow, words.allow)),
                action = stringResource(R.string.go_on),
                moves = when {
                    Need.BATTERY in needs -> listOf(stringResource(R.string.move_awake_again), stringResource(R.string.move_choose, words.allow))
                    NOTICES in needs -> listOf(stringResource(R.string.move_allow, words.allow), stringResource(R.string.move_notices))
                    else -> permissionMoves(needs, words)
                },
            )
        }
        Step.AUTOSTART -> StepWords(
            title = stringResource(R.string.step_autostart_title),
            gain = stringResource(R.string.step_autostart_gain),
            hints = if (brand.managesApps) {
                listOf(stringResource(R.string.hint_by_hand, app), stringResource(R.string.hint_by_hand_all))
            } else {
                listOf(stringResource(R.string.step_autostart_hint, app))
            },
            action = if (brand == Brand.OPPO) stringResource(R.string.open_settings) else stringResource(R.string.open_page, words.autostart),
            moves = autostartMoves(brand, words, app),
        )
        Step.NOTIFICATIONS -> StepWords(
            title = stringResource(R.string.step_notifications),
            gain = stringResource(R.string.step_notifications_gain),
            hints = listOf(stringResource(R.string.hint_turn_on, words.notificationAccess)),
            action = stringResource(R.string.open_settings),
            moves = listOf(
                stringResource(R.string.move_find_if_listed, app),
                stringResource(R.string.move_turn_on, words.notificationAccess),
                stringResource(R.string.move_allow, words.allow),
            ),
        )
        Step.PERMISSIONS -> StepWords(
            title = stringResource(R.string.step_permissions, permissionNames(needs)),
            gain = stringResource(R.string.step_permissions_gain),
            hints = listOf(stringResource(if (needs.any(::isPhotos)) R.string.hint_allow_photos else R.string.hint_allow, words.allow)),
            action = stringResource(R.string.go_on),
            moves = permissionMoves(needs, words),
        )
        Step.FILES -> StepWords(
            title = stringResource(R.string.step_files_title),
            gain = stringResource(R.string.step_files_gain),
            hints = listOf(stringResource(R.string.hint_turn_on, words.allFiles)),
            action = stringResource(R.string.open_settings),
            moves = listOf(stringResource(R.string.move_find_if_listed, app), stringResource(R.string.move_turn_on, words.allFiles)),
        )
        Step.NETWORK -> stringResource(R.string.word_always_here).let { always ->
            StepWords(
                title = stringResource(R.string.step_network),
                gain = stringResource(R.string.step_network_gain),
                hints = listOf(stringResource(R.string.hint_network, always, words.allow)),
                action = stringResource(R.string.go_on),
                moves = listOf(stringResource(R.string.move_network), stringResource(R.string.move_tick, always), stringResource(R.string.move_choose, words.allow)),
            )
        }
        Step.DEVELOPER -> buildNumberRows(brand).let { rows ->
            StepWords(
                title = stringResource(R.string.step_developer),
                gain = stringResource(R.string.developer_off_about),
                hints = listOf(rows.tap, stringResource(R.string.developer_debugging)),
                action = stringResource(R.string.open_page, rows.about),
                moves = listOf(rows.tap, stringResource(R.string.developer_debugging), stringResource(R.string.move_come_back)),
            )
        }
        Step.POPUPS -> StepWords(
            title = stringResource(R.string.step_popups),
            gain = stringResource(R.string.step_popups_gain),
            hints = listOf(stringResource(R.string.hint_turn_on, stringResource(R.string.word_popups))),
            action = stringResource(R.string.open_settings),
            moves = listOf(
                stringResource(R.string.move_find, stringResource(R.string.word_other_permissions)),
                stringResource(R.string.move_turn_on, stringResource(R.string.word_popups)),
            ),
        )
        Step.FULL_APP -> StepWords(
            title = stringResource(R.string.full_app_title),
            gain = stringResource(R.string.full_app_about),
            hints = emptyList(),
            action = stringResource(R.string.got_it),
            moves = emptyList(),
        )
    }
}

/** Where the row is that turns Developer options on: the page [about] the phone, the page in it, if any, and the row. */
internal class BuildNumberRows(val about: String, val build: String, val tap: String)

/** The makers' own names for these, with their sources in the computer's `setup/steps.rs`. */
@Composable
internal fun buildNumberRows(brand: Brand): BuildNumberRows {
    val phone = R.string.word_about_phone
    val (about, within, build) = when (brand) {
        Brand.XIAOMI -> Triple(phone, null, R.string.word_os_version)
        Brand.SAMSUNG -> Triple(phone, R.string.word_software_information, R.string.word_build_number)
        Brand.OPPO -> Triple(R.string.word_about_device, R.string.word_version, R.string.word_build_number)
        Brand.VIVO -> Triple(phone, R.string.word_version_info, R.string.word_software_version)
        Brand.HUAWEI, Brand.HONOR, Brand.STOCK -> Triple(phone, null, R.string.word_build_number)
    }
    val page = stringResource(about)
    val row = stringResource(build)
    val tap = if (within == null) stringResource(R.string.developer_tap, page, row) else stringResource(R.string.developer_tap_within, page, stringResource(within), row)
    return BuildNumberRows(page, row, tap)
}

@Composable
private fun autostartMoves(brand: Brand, words: PhoneWords, app: String): List<String> = when (brand) {
    Brand.XIAOMI -> listOf(
        stringResource(R.string.move_autostart_list, app),
        stringResource(R.string.move_autostart_xiaomi),
        stringResource(R.string.move_come_back),
    )
    Brand.HUAWEI, Brand.HONOR -> listOf(
        stringResource(R.string.move_find, words.autostart),
        stringResource(R.string.move_by_hand, app),
        stringResource(R.string.move_come_back),
    )
    Brand.OPPO -> listOf(
        stringResource(R.string.move_battery_page, app),
        stringResource(R.string.move_turn_on_both, words.autostart),
        stringResource(R.string.move_come_back),
    )
    else -> listOf(stringResource(R.string.move_autostart_list, app), stringResource(R.string.move_come_back))
}

@Composable
private fun permissionMoves(needs: List<String>, words: PhoneWords): List<String> = listOf(
    stringResource(R.string.move_permissions),
    stringResource(R.string.move_permissions_each, permissionNames(needs)),
    stringResource(R.string.move_choose, words.allow),
)

private fun isPhotos(need: String) = Need.permissionIn(need) in setOf(
    Manifest.permission.READ_MEDIA_IMAGES,
    Manifest.permission.READ_MEDIA_VIDEO,
    Manifest.permission.READ_EXTERNAL_STORAGE,
)

/** What [needs] are for, by name: "calls, contacts and photos". */
@Composable
private fun permissionNames(needs: List<String>): String {
    val names = needs.mapNotNull { need ->
        when (Need.permissionIn(need)) {
            Manifest.permission.READ_CONTACTS -> R.string.name_contacts
            Manifest.permission.READ_PHONE_STATE, Manifest.permission.READ_CALL_LOG,
            Manifest.permission.ANSWER_PHONE_CALLS, Manifest.permission.CALL_PHONE -> R.string.name_calls
            Manifest.permission.RECORD_AUDIO -> R.string.name_microphone
            Manifest.permission.CAMERA -> R.string.name_camera
            Manifest.permission.BLUETOOTH_CONNECT -> R.string.name_nearby
            else -> if (isPhotos(need)) R.string.name_photos else null
        }
    }.distinct().map { stringResource(it) }
    if (names.isEmpty()) return stringResource(R.string.name_more)
    if (names.size == 1) return names.single()
    return stringResource(R.string.name_and, names.dropLast(1).joinToString(), names.last())
}
