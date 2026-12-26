package dev.orither.ui

import kotlin.test.Test
import kotlin.test.assertEquals

class FindingTest {
    private fun found(reason: String?, network: Boolean = true, signIn: Boolean = false, internet: Boolean = true, older: String? = null) =
        findingFor(reason, older, network, signIn, internet)

    @Test
    fun whatTheComputerAnsweredCountsWhateverTheNetworkIsLike() {
        assertEquals(Finding.FINE, found("fine", network = false, internet = false))
        assertEquals(Finding.FINE, found("fine", signIn = true, internet = false))
        assertEquals(Finding.INDIRECT, found("indirect"))
        assertEquals(Finding.KEPT_APART, found("kept_apart"))
        assertEquals(Finding.VERSIONS, found("versions", internet = false))
    }

    @Test
    fun whoseOritherIsOlderIsSaidOnceItIsKnown() {
        assertEquals(Finding.OLD_HERE, found("versions", older = "this"))
        assertEquals(Finding.OLD_THERE, found("versions", older = "other"))
        assertEquals(Finding.VERSIONS, found("versions", older = "a_later_word"))
        assertEquals(Finding.FINE, found("fine", older = "this"))
    }

    @Test
    fun whatThisPhoneLacksComesBeforeTheComputer() {
        assertEquals(Finding.NO_NETWORK, found("no_answer", network = false, internet = false))
        assertEquals(Finding.SIGN_IN, found("no_internet", signIn = true, internet = false))
        assertEquals(Finding.NO_INTERNET, found("no_internet"))
        assertEquals(Finding.NO_INTERNET, found("not_known", internet = false))
    }

    @Test
    fun whatAnsweredTheLinkIsProofOfTheInternet() {
        assertEquals(Finding.NO_ANSWER, found("no_answer", internet = false))
        assertEquals(Finding.NO_SERVERS, found("no_servers", internet = false))
    }

    @Test
    fun whatNobodyKnowsIsSaidToBeUnknown() {
        for (reason in listOf(null, "not_known", "no_network", "a_later_one")) assertEquals(Finding.NOT_KNOWN, found(reason))
    }
}
