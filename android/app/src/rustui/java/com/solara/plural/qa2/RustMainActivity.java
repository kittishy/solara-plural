package com.solara.plural.qa2;

import android.app.Activity;
import android.os.Bundle;

/**
 * Host activity for the Rust-rendered UI flavor.
 *
 * Intentionally thin: all rendering, navigation between screens, API calls
 * and session handling live in the Rust native library
 * ({@code android/native}). This class only hands the Activity to Rust and
 * provides the main-thread/off-main-thread bridges Rust calls into.
 */
public class RustMainActivity extends Activity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        NativeBridge.hostActivity = this;
        NativeBridge.nativeStart(this);
    }
}
