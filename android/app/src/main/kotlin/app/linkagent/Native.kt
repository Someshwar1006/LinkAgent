package app.linkagent

import org.json.JSONObject

/** The Rust library: keys, encryption and the connection. Blocks, so never call it on the main thread. */
object Native {
    init { System.loadLibrary("linkagent") }

    @JvmStatic private external fun call(request: String): String

    fun ask(op: String, vararg fields: Pair<String, Any?>): JSONObject {
        val q = JSONObject().put("op", op)
        for ((k, v) in fields) q.put(k, v)
        return JSONObject(call(q.toString()))
    }
}
