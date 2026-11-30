package app.noctorium.engine

/** The Rust core: src/android.rs. */
internal object Native {
    init {
        System.loadLibrary("noctorium_engine")
    }

    @JvmStatic external fun create(): Long
    @JvmStatic external fun send(handle: Long, line: String)
    @JvmStatic external fun newpipe(handle: Long, line: String)
    @JvmStatic external fun next(handle: Long): String?
    @JvmStatic external fun close(handle: Long)
    @JvmStatic external fun free(handle: Long)
}
