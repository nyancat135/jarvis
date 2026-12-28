package com.jarvis.assistant.core

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

data class ChatMessage(
    val id: Long,
    val role: String,
    val content: String,
    val createdAt: Long,
)

/** Local SQLite storage for the conversation log and remembered facts. */
class HistoryStore(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "jarvis.db", null, 1) {

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            "CREATE TABLE messages (" +
                "id INTEGER PRIMARY KEY AUTOINCREMENT, " +
                "role TEXT NOT NULL, " +
                "content TEXT NOT NULL, " +
                "created_at INTEGER NOT NULL)"
        )
        db.execSQL(
            "CREATE TABLE memories (" +
                "id INTEGER PRIMARY KEY AUTOINCREMENT, " +
                "value TEXT NOT NULL, " +
                "created_at INTEGER NOT NULL)"
        )
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        // Version 1 is the first schema.
    }

    fun addMessage(role: String, content: String): ChatMessage {
        val now = System.currentTimeMillis()
        val values = ContentValues().apply {
            put("role", role)
            put("content", content)
            put("created_at", now)
        }
        val id = writableDatabase.insert("messages", null, values)
        return ChatMessage(id, role, content, now)
    }

    fun recentMessages(limit: Int = 40): List<ChatMessage> {
        val out = ArrayList<ChatMessage>()
        readableDatabase.rawQuery(
            "SELECT id, role, content, created_at FROM messages ORDER BY id DESC LIMIT ?",
            arrayOf(limit.toString())
        ).use { cursor ->
            while (cursor.moveToNext()) {
                out.add(
                    ChatMessage(
                        cursor.getLong(0),
                        cursor.getString(1),
                        cursor.getString(2),
                        cursor.getLong(3)
                    )
                )
            }
        }
        out.reverse()
        return out
    }

    fun clearMessages() {
        writableDatabase.delete("messages", null, null)
    }

    /** Returns true when a new note was saved, false when the same note already exists. */
    fun addMemory(fact: String): Boolean {
        val clean = fact.trim().trimEnd('.', '!', '?').trim()
        if (clean.isEmpty()) return false
        readableDatabase.rawQuery(
            "SELECT id FROM memories WHERE lower(value) = lower(?) LIMIT 1",
            arrayOf(clean)
        ).use { cursor ->
            if (cursor.moveToFirst()) return false
        }
        val values = ContentValues().apply {
            put("value", clean)
            put("created_at", System.currentTimeMillis())
        }
        val id = writableDatabase.insert("memories", null, values)
        return id != -1L
    }

    fun memories(limit: Int = 20): List<String> {
        val out = ArrayList<String>()
        readableDatabase.rawQuery(
            "SELECT value FROM memories ORDER BY id DESC LIMIT ?",
            arrayOf(limit.toString())
        ).use { cursor ->
            while (cursor.moveToNext()) out.add(cursor.getString(0))
        }
        out.reverse()
        return out
    }
}
