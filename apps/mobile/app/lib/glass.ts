import { colorScheme, platform, reduceMotion, type ViewStyle } from "nsh";

/** Apple's Liquid Glass material is available on iOS 26 and later. */
export const liquidGlass = platform.os === "ios" && parseFloat(platform.version) >= 26;

/**
 * Material for floating iOS chrome (composer pill, bottom sheets).
 *
 * On iOS 26+ the native material draws its own rim and elevation, so the view
 * stays transparent with no border or shadow: NSH draws a view's background
 * *over* the glass and would veil it. Older iOS gets a translucent blur
 * fallback with a near-opaque fill that keeps text contrast, and other
 * platforms keep their existing opaque theme surface.
 */
export function floatingGlass(interactive = false): ViewStyle {
  if (liquidGlass) {
    return {
      backgroundColor: "transparent",
      borderWidth: 0,
      boxShadow: "none",
      glassEffect: interactive && !reduceMotion() ? "regular interactive" : "regular",
      backdropFilter: "blur(20px)",
    };
  }
  if (platform.os === "ios") {
    return {
      backdropFilter: "blur(20px)",
      backgroundColor:
        colorScheme() === "dark" ? "rgba(48,46,43,0.92)" : "rgba(255,255,255,0.92)",
    };
  }
  return {};
}
