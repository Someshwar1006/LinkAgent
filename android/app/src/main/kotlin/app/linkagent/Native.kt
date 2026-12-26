package app.linkagent

import org.json.JSONObject

/** The Rust library: keys, encryption and the connection. Blocks, so never call it on the main thread. */
object Native {
    init { System.loadLibrary("linkagent") }

    @JvmStatic private external fun call(request: String): String

    /** A method of Android's own classes that apps are not shown. Null if there is none. */
    @JvmStatic external fun method(type: String, name: String, signature: String): java.lang.reflect.Method?

    fun ask(op: String, vararg fields: Pair<String, Any?>): JSONObject {
        val q = JSONObject().put("op", op)
        for ((k, v) in fields) q.put(k, v)
        return JSONObject(call(q.toString()))
    }
}
