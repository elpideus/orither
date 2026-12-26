package dev.orither.feature.share

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WebLinkTest {
    @Test
    fun onlyAWebLinkByItselfIsALink() {
        assertEquals("https://example.org/a?b=c", webLink(" https://example.org/a?b=c\n"))
        assertEquals("HTTP://example.org", webLink("HTTP://example.org"))
        for (text in listOf("Read this: https://example.org", "https://a.org https://b.org", "https://", "example.org", "file:///etc/passwd", "intent://x")) assertNull(text, webLink(text))
    }
}
