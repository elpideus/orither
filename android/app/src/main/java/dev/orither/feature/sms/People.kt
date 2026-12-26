package dev.orither.feature.sms

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.database.Cursor
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.Contacts
import android.provider.ContactsContract.PhoneLookup

/** Somebody in the phone's address book. */
internal data class Contact(val id: Long, val name: String)

/** The phone's address book, as far as it helps to tell whose a text is. */
internal interface People {
    /** Whom [number] belongs to. */
    fun of(number: String): List<Contact>

    /** Whom a notification means by [uri], or null when that is nobody in the address book. */
    fun at(uri: String): Contact?

    /** Everybody with exactly this [name]. */
    fun named(name: String): List<Contact>

    fun numbers(contact: Contact): List<String>
}

/**
 * The one contact whose text a notification shows, which gives no number for them. Null unless it
 * is certain: a name that two contacts have says nothing, not even beside the app's own link to one.
 */
internal fun personIn(told: Told, people: People): Contact? {
    if (told.isGroup || told.writers.size > 1) return null
    val writer = told.writers.firstOrNull()
    // A title that is not the writer's name is that of something else, such as a group.
    if (writer != null && writer.name != told.title) return null
    val contact = if (writer?.uri != null) people.at(writer.uri) else people.named(told.title).firstOrNull()
    return contact?.takeIf { people.named(it.name) == listOf(it) }
}

/** The address book, which is empty until the person lets Orither read it. */
internal class AddressBook(private val context: Context) : People {
    override fun of(number: String): List<Contact> =
        contacts(Uri.withAppendedPath(PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number)), PhoneLookup._ID, PhoneLookup.DISPLAY_NAME)

    override fun at(uri: String): Contact? {
        if (!uri.startsWith("${Contacts.CONTENT_LOOKUP_URI}/")) return null
        return contacts(Uri.parse(uri), Contacts._ID, Contacts.DISPLAY_NAME_PRIMARY).singleOrNull()
    }

    override fun named(name: String): List<Contact> =
        contacts(Contacts.CONTENT_URI, Contacts._ID, Contacts.DISPLAY_NAME_PRIMARY, "${Contacts.DISPLAY_NAME_PRIMARY} = ?", name)

    override fun numbers(contact: Contact): List<String> =
        read(Phone.CONTENT_URI, arrayOf(Phone.NUMBER), "${Phone.CONTACT_ID} = ?", "${contact.id}") { it.getString(0) }

    private fun contacts(uri: Uri, id: String, name: String, where: String? = null, vararg values: String): List<Contact> =
        read(uri, arrayOf(id, name), where, *values) { row -> row.getString(1)?.let { Contact(row.getLong(0), it) } }.distinct()

    private fun <T : Any> read(uri: Uri, columns: Array<String>, where: String?, vararg values: String, take: (Cursor) -> T?): List<T> {
        if (context.checkSelfPermission(Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) return emptyList()
        return runCatching {
            context.contentResolver.query(uri, columns, where, values, null)?.use { rows ->
                buildList { while (rows.moveToNext()) take(rows)?.let(::add) }
            }
        }.getOrNull().orEmpty()
    }
}
