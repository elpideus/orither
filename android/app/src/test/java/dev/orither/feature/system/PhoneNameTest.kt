package dev.orither.feature.system

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class PhoneNameTest {
    private fun named(own: String, soldAs: String = "", model: String = "2412DPC0AG", maker: String = "Xiaomi") =
        phoneName(own, listOf(soldAs), model, codes = setOf(model, "onyx", "onyx_eea"), maker)

    /** The same cases as `code_names_are_not_shown_to_people` in desktop/src-tauri/src/usb.rs. */
    @Test
    fun codeNamesAreNotShownToPeople() {
        listOf(
            "POCO F7", "Redmi Note 13 Pro+ 5G", "Galaxy A54 5G", "HUAWEI P30", "motorola edge 50", "moto g84 5G",
            "realme GT 6", "OnePlus 12", "Nokia 8.3 5G", "Anna’s A54",
        ).forEach { assertTrue(isAName(it), it) }
        listOf(
            "SM-A546B", "25053PC47G", "CPH2581", "RMX3851", "ELE-L29", "XT2321-3", "XQ-DQ54", "V2318", "alioth",
            "sdk_gphone64_x86_64", "sdk gphone64 x86 64", "SAMSUNG_Android", "SM8550-MTP", "null", "vivo", "MTP", "",
        ).forEach { assertFalse(isAName(it), it) }
    }

    @Test
    fun thePhonesOwnNameComesFirstThenTheOneItIsSoldUnder() {
        assertEquals("Anna’s phone", named("Anna’s phone", soldAs = "POCO F7"))
        assertEquals("Luna", named("Luna", soldAs = "POCO F7"))
        assertEquals("POCO F7", named("2412DPC0AG", soldAs = "POCO F7"))
        assertEquals("POCO F7", named("ONYX", soldAs = "POCO F7"))
        assertEquals("Pixel 8", named("", model = "Pixel 8", maker = "Google"))
    }

    @Test
    fun aPhoneWithNothingButCodesIsItsMakersPhone() {
        assertEquals("Xiaomi phone", named("2412DPC0AG"))
        assertEquals("Google phone", named("sdk_gphone64_x86_64", model = "sdk_gphone64_x86_64", maker = "Google"))
        assertEquals("Fairphone phone", named("", model = "FP5", maker = "Fairphone"))
        assertEquals("phone", named("", maker = ""))
    }
}
