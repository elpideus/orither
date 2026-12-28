package dev.orither.stage

import android.content.res.Configuration
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.tooling.preview.PreviewParameter
import androidx.compose.ui.tooling.preview.PreviewParameterProvider
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.link.Peer
import dev.orither.ui.Bone
import dev.orither.ui.CableDrawing
import dev.orither.ui.ComputerCard
import dev.orither.ui.ComputerChoice
import dev.orither.ui.ComputersComing
import dev.orither.ui.Group
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalLooks
import dev.orither.ui.LocalMemory
import dev.orither.ui.MainButton
import dev.orither.ui.Memory
import dev.orither.ui.NavRow
import dev.orither.ui.Notice
import dev.orither.ui.Orbit
import dev.orither.ui.OritherTheme
import dev.orither.ui.PlainButton
import dev.orither.ui.QuietButton
import dev.orither.ui.Skeleton
import dev.orither.ui.SwitchRow
import dev.orither.ui.guide.Brand
import dev.orither.ui.guide.Drawing
import dev.orither.ui.guide.LocalBrand
import dev.orither.ui.guide.LocalPhoneWords
import dev.orither.ui.guide.RestrictedDrawing
import dev.orither.ui.guide.Step
import dev.orither.ui.guide.rememberPhoneWords
import dev.orither.ui.page

/** Light, dark, and with text at twice its size on a small phone. */
@Preview(name = "light", widthDp = 400)
@Preview(name = "dark", widthDp = 400, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Preview(name = "large text", widthDp = 360, fontScale = 2f)
private annotation class Looks

@Composable
private fun Shown(content: @Composable () -> Unit) {
    val context = LocalContext.current
    CompositionLocalProvider(LocalBackend provides remember { FakeBackend() }, LocalMemory provides remember { Memory(context, "preview") }, LocalLooks provides remember { FakeLooks() }) {
        OritherTheme(dynamic = false) {
            Column(
                Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.page).padding(16.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterHorizontally,
            ) { content() }
        }
    }
}

private class Computers : PreviewParameterProvider<Peer> {
    override val values = sequenceOf(
        FakeBackend.peer("a", "Studio PC", "local"),
        FakeBackend.peer("b", "Maria's MacBook with a very long name", "relay"),
        FakeBackend.peer("c", "Work laptop", null),
    )
}

@Looks
@Composable
private fun Card(@PreviewParameter(Computers::class) computer: Peer) = Shown {
    ComputerCard(computer, onSwitch = {}) {}
}

@Looks
@Composable
private fun Rows() = Shown {
    Group("On your computer's screen") {
        row { SwitchRow("Notifications", "On", true, R.drawable.ic_bell, onOpen = {}) {} }
        row { SwitchRow("Screen", "Asks you each time", true, R.drawable.ic_screen, onOpen = {}) {} }
        row { SwitchRow("Calls and contacts", "Off", false, R.drawable.ic_phone, onOpen = {}) {} }
        row { NavRow("Text messages", about = "Needs the cable once", icon = R.drawable.ic_message) {} }
        row { NavRow("Tap Orither.", number = 2, onClick = null) }
    }
}

@Looks
@Composable
private fun Notices() = Shown {
    Notice("Stay connected", icon = R.drawable.ic_tune, title = "1 thing is off", action = "Turn on")
    Notice("You turned this off. No computer can use it, or turn it on again.")
}

@Looks
@Composable
private fun Buttons() = Shown {
    MainButton("Open Autostart", Modifier.fillMaxWidth(), R.drawable.ic_open_out) {}
    MainButton("Send", Modifier.fillMaxWidth(), enabled = false) {}
    QuietButton("Do it on the phone instead", Modifier.fillMaxWidth()) {}
    PlainButton("Not now") {}
}

@Looks
@Composable
private fun Linking() = Shown {
    CableDrawing(plugged = false)
    CableDrawing(plugged = true)
    Orbit(160.dp)
}

/** What has not come yet, over what it will be: both are as high. */
@Looks
@Composable
private fun Waiting() = Shown {
    ComputersComing(before = 2)
    ComputerChoice(listOf(FakeBackend.peer("studio", "Studio PC", "local"), FakeBackend.peer("laptop", "Travel laptop", "internet")), "studio", {})
    Skeleton("Starting the picture…", Modifier.fillMaxWidth().aspectRatio(16 / 9f)) { Bone(Modifier.fillMaxSize(), RectangleShape) }
}

@Looks
@Composable
private fun Splash() = Shown { Image(painterResource(R.drawable.splash_mark), null) }

private class Brands : PreviewParameterProvider<Brand> {
    override val values = Brand.entries.asSequence()
}

@Preview(widthDp = 340)
@Preview(widthDp = 340, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
private fun Drawings(@PreviewParameter(Brands::class) brand: Brand) = Shown {
    CompositionLocalProvider(LocalBrand provides brand, LocalPhoneWords provides rememberPhoneWords(brand)) {
        Step.entries.filter { it != Step.FULL_APP }.forEach { Drawing(it) }
        RestrictedDrawing()
    }
}
