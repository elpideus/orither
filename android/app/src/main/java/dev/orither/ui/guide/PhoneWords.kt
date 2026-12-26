package dev.orither.ui.guide

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import dev.orither.R

private const val SETTINGS = "com.android.settings"

/**
 * What the switches are called on this phone, in its language: read from the phone's own Settings
 * app, so that the guide names a row just as the person will see it. Makers rename some of them and
 * some phones keep them to themselves; then the guide says what they are called in English.
 */
internal class PhoneWords(
    val downloadedApps: String,
    val useOrither: String,
    val restricted: String,
    val notificationAccess: String,
    val allFiles: String,
    val autostart: String,
    val allow: String,
) {
    companion object {
        fun of(context: Context, brand: Brand): PhoneWords {
            val settings = resources(context, SETTINGS)
            val app = context.getString(R.string.app_name)
            val downloaded = if (brand == Brand.SAMSUNG) "installed_services" else "user_installed_services_category_title"
            return PhoneWords(
                downloadedApps = settings.word(downloaded) ?: context.getString(if (brand == Brand.SAMSUNG) R.string.word_installed_apps else R.string.word_downloaded_apps),
                useOrither = settings.word("accessibility_service_primary_switch_title", app) ?: context.getString(R.string.word_use_orither),
                restricted = settings.word("app_restricted_settings_lockscreen_title") ?: context.getString(R.string.word_restricted),
                notificationAccess = settings.word("notification_access_detail_switch") ?: context.getString(R.string.word_notification_access),
                allFiles = settings.word("permit_manage_external_storage") ?: context.getString(R.string.word_all_files),
                autostart = autostart(context, brand),
                allow = resources(context, "com.android.permissioncontroller").word("grant_dialog_button_allow")
                    ?: resources(context, "com.google.android.permissioncontroller").word("grant_dialog_button_allow")
                    ?: context.getString(R.string.word_allow),
            )
        }

        /** The page's own title says it in the phone's language. */
        private fun autostart(context: Context, brand: Brand): String {
            val page = autostartPages(brand).firstNotNullOfOrNull { context.packageManager.resolveActivity(it, PackageManager.MATCH_DEFAULT_ONLY) }
            return page?.activityInfo?.takeIf { it.labelRes != 0 }?.loadLabel(context.packageManager)?.toString()
                ?: context.getString(
                    when (brand) {
                        Brand.OPPO -> R.string.word_auto_launch
                        Brand.HUAWEI, Brand.HONOR -> R.string.word_app_launch
                        else -> R.string.word_autostart
                    },
                )
        }

        private fun resources(context: Context, app: String): Resources? =
            runCatching { context.packageManager.getResourcesForApplication(app) }.getOrNull()

        @SuppressLint("DiscouragedApi")
        private fun Resources?.word(name: String, vararg with: Any): String? {
            val settings = this ?: return null
            val id = listOf(SETTINGS, "com.android.permissioncontroller").firstNotNullOfOrNull { pack ->
                settings.getIdentifier(name, "string", pack).takeIf { it != 0 }
            } ?: return null
            return runCatching { settings.getString(id, *with) }.getOrNull()?.takeIf(String::isNotBlank)
        }
    }
}

internal val LocalPhoneWords = compositionLocalOf<PhoneWords> { error("no words") }

@Composable
internal fun rememberPhoneWords(brand: Brand): PhoneWords {
    val context = LocalContext.current
    // The phone's language may change while the app stays open.
    return remember(brand, LocalConfiguration.current) { PhoneWords.of(context, brand) }
}
