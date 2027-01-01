package tools.scramble.ui

import android.annotation.TargetApi
import android.os.OutcomeReceiver
import android.util.Log

/** Android answers only a class of the app's own. */
@TargetApi(31)
class Answer : OutcomeReceiver<Any, Exception> {
    override fun onResult(result: Any) = Unit

    override fun onError(error: Exception) {
        Log.w("scramble", "the window keeps its size", error)
    }
}
