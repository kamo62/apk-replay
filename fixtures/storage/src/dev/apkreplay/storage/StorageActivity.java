package dev.apkreplay.storage;

import android.app.Activity;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.os.Handler;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class StorageActivity extends Activity {
    int count;
    TextView countText;
    SharedPreferences prefs;
    Handler handler;

    void updateLabel() {
        countText.setText(count == 0 ? "Count: 0" : count == 1 ? "Count: 1" : "Count: 2");
    }

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        prefs = getSharedPreferences("counter", 0);
        count = prefs.getInt("count", 0);
        handler = new Handler();

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        countText = new TextView(this);
        updateLabel();
        root.addView(countText);

        Button increment = new Button(this);
        increment.setText("Increment");
        increment.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View view) {
                handler.postDelayed(new Runnable() {
                    @Override
                    public void run() {
                        if (count < 2) {
                            count++;
                        }
                        prefs.edit().putInt("count", count).apply();
                        updateLabel();
                    }
                }, 4000L);
            }
        });
        root.addView(increment);
        setContentView(root);
    }
}
