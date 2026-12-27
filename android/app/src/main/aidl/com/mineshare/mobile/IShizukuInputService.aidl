package com.mineshare.mobile;

interface IShizukuInputService {
    void injectMotion(
        int action,
        int actionButton,
        int buttonState,
        float x,
        float y,
        float hScroll,
        float vScroll,
        long downTime,
        int source
    );
    void injectKey(int keyCode, boolean down, int metaState);
    void destroy();
}
