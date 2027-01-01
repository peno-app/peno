import { computed, effect, Image, Overlay, signal, Text, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { titleBar } from "nsh/desktop";
import { Overlays, type Preview } from "peno/native";
import { tr } from "../../lib/i18n";
import { Icon, icons } from "../../ui";
import { overlays } from "./store";

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 8;

function Control(props: { testID: string; label: string; onPress: () => void; class: string; children: JSX.Element }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      onPress={() => props.onPress()}
      class={`items-center justify-center hover:bg-rail-foreground/12 active:opacity-65 focus-visible:outline-2 focus-visible:outline-ring ${props.class}`}
    >
      {props.children}
    </BaseButton>
  );
}

function Viewer(props: { image: Preview }) {
  const zoom = signal(1);
  const pan = signal({ x: 0, y: 0 });
  let drag: { x: number; y: number; panX: number; panY: number } | undefined;
  const reset = () => {
    zoom.set(1);
    pan.set({ x: 0, y: 0 });
    drag = undefined;
  };
  const source = computed(() => props.image.src);
  effect(() => {
    source();
    reset();
  });
  const setZoom = (next: number) => {
    const clamped = Math.min(Math.max(next, MIN_ZOOM), MAX_ZOOM);
    zoom.set(clamped);
    if (clamped <= 1) pan.set({ x: 0, y: 0 });
  };
  const close = () => Overlays.closeImage();
  return (
    <Overlay testID="image-viewer" class="absolute inset-0 flex-col items-center justify-center" onCancel={close}>
      <View testID="image-viewer-backdrop" class="absolute inset-0 bg-scrim/92" onPress={close} />
      <View
        class="relative h-[72%] w-[80%] items-center justify-center overflow-hidden"
        onWheel={(event) => {
          const delta = event.deltaMode === "lines" ? event.delta.y * 16 : event.delta.y;
          if (delta !== 0) setZoom(zoom() * Math.exp(-delta * 0.01));
        }}
        onStartShouldSetResponder={() => zoom() > 1}
        onResponderGrant={(event) => {
          drag = { x: event.pageX, y: event.pageY, panX: pan().x, panY: pan().y };
        }}
        onResponderMove={(event) => {
          if (drag) pan.set({ x: drag.panX + event.pageX - drag.x, y: drag.panY + event.pageY - drag.y });
        }}
        onResponderRelease={() => {
          drag = undefined;
        }}
      >
        <Image
          testID="image-viewer-picture"
          src={props.image.src}
          accessibilityLabel={props.image.alt}
          onPress={(event) => event.clickCount >= 2 && reset()}
          class="size-full rounded-md object-contain"
          style={{ transform: [{ translateX: pan().x }, { translateY: pan().y }, { scale: zoom() }] }}
        />
      </View>
      <Text class="truncate absolute top-[5.5%] max-w-[78%] text-base font-medium text-rail-foreground" style={{ paddingHorizontal: titleBar().right }}>
        {props.image.alt}
      </Text>
      <View testID="image-viewer-toolbar" class="absolute right-0 bottom-[18px] left-0 flex-row justify-center">
        <View class="flex-row items-center gap-3 rounded-2xl border border-rail-foreground/14 bg-rail-bg px-4 py-2">
          <Control testID="image-viewer-zoom-out" label={tr("Zoom out", "缩小")} class="size-8 rounded-lg" onPress={() => setZoom(zoom() / 1.2)}>
            <Icon svg={icons.minus} size={20} tone="rail-foreground" />
          </Control>
          <Control testID="image-viewer-zoom-reset" label={tr("Reset zoom", "重置缩放")} class="min-w-[52px] cursor-pointer rounded-lg px-1.5 py-[5px]" onPress={reset}>
            <Text class="text-xs text-rail-foreground">{`${Math.round(zoom() * 100)}%`}</Text>
          </Control>
          <Control testID="image-viewer-zoom-in" label={tr("Zoom in", "放大")} class="size-8 rounded-lg" onPress={() => setZoom(zoom() * 1.2)}>
            <Icon svg={icons.plus} size={20} tone="rail-foreground" />
          </Control>
        </View>
      </View>
      <View class="absolute top-6" style={{ right: 24 + titleBar().right }}>
        <Control testID="image-viewer-close" label={tr("Close image", "关闭图片")} class="size-12 rounded-xl" onPress={close}>
          <Icon svg={icons.close} size={23} tone="rail-foreground" />
        </Control>
      </View>
    </Overlay>
  );
}

export function ImageViewer() {
  return <If when={overlays()?.image}>{(image) => <Viewer image={image()} />}</If>;
}
