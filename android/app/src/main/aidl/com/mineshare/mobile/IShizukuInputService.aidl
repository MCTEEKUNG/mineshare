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
    boolean supportsUhidMouse();
    oneway void uhidOpen(int screenW, int screenH, int entryX, int entryY);
    oneway void uhidMove(int dx, int dy);
    oneway void uhidButtons(int buttonMask);
    oneway void uhidScroll(int vWheel, int hWheel);
    oneway void uhidPark(int screenW, int screenH);
    oneway void uhidClose();
    oneway void expandNotifications();
    oneway void setSystemPointerSpeed(int speed);
    oneway void setRotation(boolean automatic, int rotation);
    oneway void openAppSearch();
    void destroy();
}
