//! The injected DLL and Vulkan layer. Stays thin: draws the RGBA image the app
//! sends as a texture, measures frames, limits FPS and forwards input; all
//! logic, fonts included, lives in the app.
