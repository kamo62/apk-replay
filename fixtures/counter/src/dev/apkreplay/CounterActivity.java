package dev.apkreplay;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class CounterActivity extends Activity {
    int count;
    TextView countText;

    static int compute(int value) {
        if (value < 3) {
            return 7;
        }
        return value * 2;
    }

    public static int probe() {
        return compute(4) + compute(2);
    }

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);

        countText = new TextView(this);
        countText.setText("Count: 0");
        root.addView(countText);

        Button advance = new Button(this);
        advance.setText("Increment");
        advance.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View view) {
                if (count < 2) {
                    count++;
                }
                countText.setText(count == 1 ? "Count: 1" : "Count: 2");
            }
        });
        root.addView(advance);
        setContentView(root);
    }
}
