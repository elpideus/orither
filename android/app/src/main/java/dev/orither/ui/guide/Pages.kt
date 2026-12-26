package dev.orither.ui.guide

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.core.net.toUri
import dev.orither.feature.access.Need
import dev.orither.feature.control.CONTROL
import dev.orither.feature.notifications.LISTENER
import dev.orither.ui.appDetails

/** Android scrolls to the row with this key and lights it up, on phones whose Settings take the hint. */
private const val ROW = ":settings:fragment_args_key"
private const val ROW_ARGUMENTS = ":settings:show_fragment_args"

/**
 * The pages where [need] is turned on, best first. This phone may lack some: makers move and rename
 * them, so the last is always Orither's own page in the phone's list of apps, which every phone has.
 */
internal fun pagesFor(context: Context, need: String, brand: Brand = Brand.phone): List<Intent> {
    val own = "package:${context.packageName}".toUri()
    val pages = when (need) {
        Need.ACCESSIBILITY -> listOf(highlighted(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS), CONTROL.flattenToString()))
        Need.NOTIFICATION_ACCESS -> listOfNotNull(
            Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, LISTENER)
                .takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.R },
            highlighted(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS), LISTENER),
        )
        Need.ALL_FILES -> if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) emptyList() else listOf(
            Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, own),
            Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
        )
        Need.BATTERY -> listOf(
            Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, own),
            Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
        )
        Need.AUTOSTART -> autostartPages(brand)
        // Android hides the page of Developer options while they are off.
        Need.DEVELOPER -> listOf(Intent(Settings.ACTION_DEVICE_INFO_SETTINGS))
        Need.BACKGROUND_WINDOWS -> listOf(
            Intent("miui.intent.action.APP_PERM_EDITOR").putExtra("extra_pkgname", context.packageName),
        )
        NOTICES -> listOf(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
        else -> emptyList()
    }
    return pages + appDetails(context.packageName)
}

/**
 * Where each maker keeps "may start by itself". The names are from AutoStarter and Key Mapper, which
 * collect them from their users; where none is known to work, Orither's page in the list of apps has it.
 */
internal fun autostartPages(brand: Brand): List<Intent> = when (brand) {
    Brand.XIAOMI -> listOf(
        Intent("miui.intent.action.OP_AUTO_START"),
        page("com.miui.securitycenter", "com.miui.permcenter.autostart.AutoStartManagementActivity"),
    )
    Brand.OPPO -> listOf(
        page("com.coloros.safecenter", "com.coloros.safecenter.startupapp.StartupAppListActivity"),
        page("com.coloros.safecenter", "com.coloros.safecenter.permission.startup.StartupAppListActivity"),
        page("com.oppo.safe", "com.oppo.safe.permission.startup.StartupAppListActivity"),
    )
    Brand.VIVO -> listOf(page("com.vivo.permissionmanager", "com.vivo.permissionmanager.activity.BgStartUpManagerActivity"))
    Brand.HUAWEI -> listOf(
        page("com.huawei.systemmanager", "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity"),
        page("com.huawei.systemmanager", "com.huawei.systemmanager.optimize.process.ProtectActivity"),
    )
    Brand.HONOR, Brand.SAMSUNG, Brand.STOCK -> emptyList()
}

private fun page(app: String, name: String) = Intent().setComponent(ComponentName(app, name))

private fun highlighted(page: Intent, row: String) = page
    .putExtra(ROW, row)
    .putExtra(ROW_ARGUMENTS, Bundle().apply { putString(ROW, row) })

/** Opens the first of [pages] that this phone has. */
internal fun Context.openFirst(pages: List<Intent>): Boolean = pages.any { page ->
    try {
        startActivity(page)
        true
    } catch (_: ActivityNotFoundException) {
        false
    } catch (_: SecurityException) {
        // Some phones keep the page for their own apps.
        false
    }
}
