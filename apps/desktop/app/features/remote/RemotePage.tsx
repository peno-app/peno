import { Image, Scroll, signal, Text, View, type InputRef, type JSX } from "nsh";
import { Dialog, Input, Radio, RadioGroup } from "nsh/base";
import { Remote, type PairedDevice, type RemoteState, type Route } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, Icon, IconButton, icons, PageHeader, Switch, ToolbarAction, type IconTone } from "../../ui";

const remote = live<RemoteState>(() => Remote.state());

/** `undefined` while closed; no `route` adds one. */
type Editor = { kind: "rename" } | { kind: "route"; route?: Route };

const FIELD = "h-[38px] w-full min-w-0 rounded-[9px] border bg-card px-3 text-[13px] text-foreground focus:outline-2 focus:outline-ring";

function SectionTitle(props: { children: string }) {
  return (
    <Text role="header" accessibilityLevel={2} class="text-base leading-[22px] font-semibold text-foreground">
      {props.children}
    </Text>
  );
}

function Description(props: { children: string }) {
  return <Text class="text-sm leading-[21px] text-muted-foreground">{props.children}</Text>;
}

function FieldLabel(props: { children: string }) {
  return <Text class="text-sm leading-5 font-medium text-foreground">{props.children}</Text>;
}

function DeviceRow(props: { state: RemoteState }) {
  return (
    <View class="w-full flex-row items-center gap-5">
      <View class="size-12 shrink-0 items-center justify-center rounded-[13px] bg-muted">
        <Icon svg={icons.monitor} size={27} />
      </View>
      <View class="min-w-0 flex-1 gap-1.5">
        <Text testID="mobile-device-name" class="truncate text-[17px] font-semibold text-foreground">
          {props.state.deviceName}
        </Text>
        <Text testID="mobile-device-info" class="truncate text-[13px] text-muted-foreground">
          {props.state.deviceInfo}
        </Text>
      </View>
    </View>
  );
}

function StatusText(props: { children: string }) {
  return (
    <Text testID="share-status" class="text-sm leading-[21px] text-muted-foreground">
      {props.children}
    </Text>
  );
}

function StartButton() {
  return <ToolbarAction testID="share-start" icon={icons.qr} label={tr("Generate pairing code", "生成配对码")} primary onPress={() => Remote.start()} />;
}

function CancelButton() {
  return (
    <Button testID="share-stop" variant="outline" onPress={() => Remote.stop()}>
      {tr("Cancel", "取消")}
    </Button>
  );
}

function ScanPanel(props: { state: RemoteState }) {
  const label = () => {
    if (props.state.phase === "copied") return tr("Pairing code copied", "配对码已复制");
    if (props.state.phase === "copyFailed") return tr("Copy blocked", "复制被拦截");
    return tr("Waiting for scan", "等待手机扫码");
  };
  const tone = (): IconTone => {
    if (props.state.phase === "copied") return "success";
    return props.state.phase === "copyFailed" ? "destructive" : "foreground";
  };
  return (
    <View class="w-full min-h-[192px] flex-row items-center gap-6">
      {/* The code stays on white in either appearance so cameras can read it. */}
      <View testID="share-qr" class="size-[184px] shrink-0 items-center justify-center overflow-hidden rounded-lg bg-qr-paper">
        <If
          when={props.state.qr}
          else={
            <Text class="px-3 text-center text-sm text-qr-ink">
              {tr("QR unavailable. Copy the pairing code instead.", "无法生成二维码，请复制配对码。")}
            </Text>
          }
        >
          {(svg) => (
            <Image
              src={`data:image/svg+xml;utf8,${encodeURIComponent(svg())}`}
              accessibilityLabel={tr("Pairing QR code", "配对二维码")}
              class="size-full"
            />
          )}
        </If>
      </View>
      <View class="min-w-0 flex-1 gap-[18px]">
        <View class="flex-row items-center gap-2">
          <Icon svg={icons.signal} size={19} tone={tone()} />
          <Text class={`text-base font-semibold ${tone() === "success" ? "text-success" : tone() === "destructive" ? "text-destructive" : "text-foreground"}`}>
            {label()}
          </Text>
        </View>
        <StatusText>{props.state.status}</StatusText>
        <View class="mt-3 flex-row items-center gap-2.5">
          <ToolbarAction
            testID="share-copy"
            icon={icons.copy}
            label={props.state.phase === "copied" ? tr("Copied", "已复制") : tr("Copy pairing code", "复制配对码")}
            primary
            onPress={() => Remote.copyInvitation()}
          />
          <CancelButton />
        </View>
      </View>
    </View>
  );
}

function VerifyPanel(props: { state: RemoteState }) {
  return (
    <View class="w-full min-h-[192px] justify-center gap-4">
      <View class="flex-row items-center gap-3">
        <Icon svg={icons.lock} size={19} />
        <SectionTitle>{tr("Compare with your phone", "请与手机上的验证码核对")}</SectionTitle>
      </View>
      <Text testID="share-code" class="font-mono text-[33px] font-semibold text-foreground">
        {props.state.code}
      </Text>
      <StatusText>{props.state.status}</StatusText>
      <View class="flex-row gap-2.5">
        <ToolbarAction testID="share-allow" icon={icons.check} label={tr("Codes match · Allow", "验证码一致，允许访问")} primary onPress={() => Remote.confirm()} />
        <CancelButton />
      </View>
    </View>
  );
}

function FailurePanel(props: { state: RemoteState }) {
  return (
    <View class="w-full min-h-[192px] justify-center gap-6">
      <View class="flex-row items-center gap-3">
        <Icon svg={icons.warning} size={24} tone="destructive" />
        <Text class="text-[17px] font-semibold text-foreground">
          {props.state.expired ? tr("Pairing code expired", "配对码已过期") : tr("Connection failed", "连接失败")}
        </Text>
      </View>
      <StatusText>{props.state.status}</StatusText>
      <View class="flex-row">
        <StartButton />
      </View>
    </View>
  );
}

const toneClass: Record<string, string> = {
  success: "text-success",
  "brand-accent": "text-brand-accent",
  warning: "text-warning",
  "muted-foreground": "text-muted-foreground",
  destructive: "text-destructive",
};
const dotClass: Record<string, string> = {
  success: "bg-success",
  "brand-accent": "bg-brand-accent",
  warning: "bg-warning",
  "muted-foreground": "bg-muted-foreground",
  destructive: "bg-destructive",
};

function Phone(props: { device: PairedDevice; state: RemoteState }) {
  const editing = signal(false);
  const draft = signal("");
  const id = () => props.device.id;
  const action = (label: string) => `${label} ${props.device.name}`;
  const save = () => {
    Remote.setAlias(id(), draft());
    editing.set(false);
  };
  return (
    <View testID={`share-device-${id()}`} class="w-full min-h-[68px] flex-row items-center gap-3.5 border-b border-border bg-settings-nav-bg py-3">
      <View class="w-[30px] items-center">
        <Icon svg={icons.phone} size={21} />
      </View>
      <View class="min-w-0 flex-1 gap-1">
        <If
          when={editing()}
          else={
            <View class="w-full flex-row items-center gap-1.5">
              <View testID={`share-device-name-${id()}`} class="min-w-0 shrink">
                <Text class="truncate text-[15px] font-medium text-foreground">{props.device.name}</Text>
              </View>
              <IconButton
                testID={`share-device-alias-${id()}`}
                label={action(tr("Set alias", "设置别名"))}
                icon={icons.pencil}
                onPress={() => {
                  draft.set(props.device.name);
                  editing.set(true);
                }}
              />
            </View>
          }
        >
          <View class="w-full flex-row items-center gap-1.5">
            <Input
              testID={`share-device-alias-input-${id()}`}
              accessibilityLabel={tr("Phone alias", "手机别名")}
              value={draft()}
              autoFocus
              selectTextOnFocus
              maxLength={props.state.deviceNameMax}
              onChange={({ value }) => draft.set(value)}
              onSubmit={save}
              onKeyPress={(event) => event.key === "Escape" && editing.set(false)}
              class={`${FIELD} flex-1 border-input`}
            />
            <Button variant="primary" size="sm" onPress={save}>
              {tr("Save", "保存")}
            </Button>
            <Button size="sm" onPress={() => editing.set(false)}>
              {tr("Cancel", "取消")}
            </Button>
          </View>
        </If>
        <View class="flex-row items-center gap-1.5">
          <View class={`size-[7px] shrink-0 rounded-full ${dotClass[props.device.tone]}`} />
          <View testID={`share-device-status-${id()}`} class="min-w-0 flex-1 flex-row flex-wrap items-center">
            <Text class={`text-[13px] ${toneClass[props.device.tone]}`}>{props.device.status}</Text>
            <If when={props.device.latency}>
              {(latency) => (
                <Text class={`text-[13px] font-medium ${toneClass[props.device.latencyTone ?? "muted-foreground"]}`}>
                  {` · ${latency()}`}
                </Text>
              )}
            </If>
          </View>
        </View>
        <If when={props.device.detail}>
          <View testID={`share-device-detail-${id()}`}>
            <Text class="truncate text-xs text-muted-foreground">{props.device.detail}</Text>
          </View>
        </If>
      </View>
      <If when={props.device.repair}>
        <Button
          testID={`share-device-repair-${id()}`}
          variant="outline"
          size="sm"
          accessibilityLabel={action(tr("Re-pair", "重新配对"))}
          disabled={props.state.busy}
          onPress={() => Remote.start()}
        >
          {tr("Re-pair", "重新配对")}
        </Button>
      </If>
      <If when={props.device.retry}>
        <Button
          testID={`share-device-retry-${id()}`}
          variant="outline"
          size="sm"
          accessibilityLabel={action(tr("Retry", "重试"))}
          onPress={() => Remote.retry(id())}
        >
          {tr("Retry", "重试")}
        </Button>
      </If>
      <Button
        testID={`share-device-disconnect-${id()}`}
        variant="outline"
        size="sm"
        accessibilityLabel={action(tr("Unpair", "解除配对"))}
        onPress={() => Remote.unpair(id())}
      >
        {tr("Unpair", "解除配对")}
      </Button>
    </View>
  );
}

function PairCard(props: { state: RemoteState }) {
  const idle = () => props.state.phase === "off";
  const paired = () => props.state.devices.length > 0;
  const scanning = () => ["invite", "copied", "copyFailed"].includes(props.state.phase);
  return (
    <View class="w-full gap-[18px]">
      <SectionTitle>{tr("Pair a phone", "配对手机")}</SectionTitle>
      <If
        when={idle() && !paired()}
        else={
          <View class="w-full gap-5 rounded-2xl border border-border bg-settings-nav-bg p-[19px]">
            <If when={scanning()}>
              <ScanPanel state={props.state} />
            </If>
            <If when={props.state.phase === "verify"}>
              <VerifyPanel state={props.state} />
            </If>
            <If when={props.state.phase === "failed"}>
              <FailurePanel state={props.state} />
            </If>
            <If when={props.state.phase === "connecting" || props.state.phase === "confirmed"}>
              <View class="w-full min-h-[84px] flex-row items-center gap-3">
                <View class="animate-spin motion-reduce:animate-none">
                  <Icon svg={icons.signal} size={19} />
                </View>
                <View class="min-w-0 flex-1">
                  <StatusText>{props.state.status}</StatusText>
                </View>
                <CancelButton />
              </View>
            </If>
            <If when={paired()}>
              <View testID="share-devices" class="w-full">
                <Each of={props.state.devices} key={(device) => device.key}>
                  {(device) => <Phone device={device()} state={props.state} />}
                </Each>
              </View>
            </If>
            <If when={idle()}>
              <View class="flex-row items-center gap-6">
                <View class="min-w-0 flex-1">
                  <StatusText>{props.state.status}</StatusText>
                </View>
                <StartButton />
              </View>
            </If>
          </View>
        }
      >
        <View class="mb-4 min-h-11 flex-row items-center justify-between gap-6">
          <View class="min-w-0 max-w-[368px] flex-1">
            <StatusText>{props.state.status}</StatusText>
          </View>
          <StartButton />
        </View>
      </If>
    </View>
  );
}

function RouteRow(props: { state: RemoteState; route?: Route; onEdit: (route: Route) => void }) {
  const id = () => props.route?.id ?? "";
  const name = () => props.route?.name ?? tr("Peno official relay", "Peno 官方中转");
  const selected = () => props.state.selectedRoute === id();
  return (
    <View class="w-full min-h-[55px] flex-row items-center gap-2 border-b border-border">
      <Radio
        testID={props.route ? `route-item-${id()}` : "route-official"}
        accessibilityLabel={name()}
        checked={selected()}
        disabled={props.state.busy}
        onChange={({ checked }) => checked && Remote.selectRoute(id())}
        class="min-h-10 min-w-0 flex-1 flex-row items-center gap-3.5 rounded-lg pl-[3px] hover:bg-muted active:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
      >
        <View class={`size-4 shrink-0 items-center justify-center rounded-full border-[1.5px] ${selected() ? "border-ring" : "border-input"}`}>
          <View class={`size-2 rounded-full bg-ring transition-opacity motion-reduce:transition-none ${selected() ? "opacity-100" : "opacity-0"}`} />
        </View>
        <Text class="truncate w-[179px] max-w-[40%] text-sm font-medium text-foreground">{name()}</Text>
        <Text class={`truncate min-w-0 flex-1 text-[13px] text-muted-foreground ${props.route ? "font-mono" : ""}`}>
          {props.route?.url ?? tr("Default", "默认")}
        </Text>
      </Radio>
      <If when={props.route}>
        {(route) => (
          <View class="shrink-0 flex-row items-center gap-2">
            <IconButton
              testID={`route-edit-${route().id}`}
              label={`${tr("Edit route", "编辑线路")} ${route().name}`}
              icon={icons.pencil}
              disabled={props.state.busy}
              onPress={() => props.onEdit(route())}
            />
            <IconButton
              testID={`route-delete-${route().id}`}
              label={`${tr("Delete route", "删除线路")} ${route().name}`}
              icon={icons.trash}
              disabled={props.state.busy}
              onPress={() => Remote.removeRoute(route().id)}
            />
          </View>
        )}
      </If>
    </View>
  );
}

function Routes(props: { state: RemoteState; onEdit: (route?: Route) => void }) {
  return (
    <View class="w-full gap-4">
      <View class="flex-row items-center justify-between">
        <SectionTitle>{tr("Connection route", "连接线路")}</SectionTitle>
        <ToolbarAction testID="route-add" icon={icons.plus} label={tr("Add route…", "添加线路…")} disabled={props.state.busy} onPress={() => props.onEdit()} />
      </View>
      <Description>
        {tr("New pairing codes include the selected route. LAN access works independently.", "新配对码会包含所选线路。局域网访问独立生效。")}
      </Description>
      <RadioGroup axis="vertical" accessibilityLabel={tr("Connection route", "连接线路")} class="w-full flex-col">
        <RouteRow state={props.state} onEdit={props.onEdit} />
        <Each of={props.state.routes} key={(route) => route.id}>
          {(route) => <RouteRow state={props.state} route={route()} onEdit={props.onEdit} />}
        </Each>
      </RadioGroup>
    </View>
  );
}

function Option(props: { testID: string; label: string; help: string; checked: boolean; onChange: (next: boolean) => void }) {
  return (
    <View class="w-full flex-row items-center gap-4 pr-1">
      <View class="min-w-0 flex-1 gap-1">
        <Text class="text-[15px] leading-[22px] font-medium text-foreground">{props.label}</Text>
        <Description>{props.help}</Description>
      </View>
      <Switch testID={props.testID} label={props.label} checked={props.checked} onChange={props.onChange} />
    </View>
  );
}

function FormDialog(props: {
  testID: string;
  overlayID: string;
  dismissID: string;
  cancelID: string;
  saveID: string;
  title: string;
  class: string;
  onClose: () => void;
  onSave: () => void;
  children: JSX.Element;
}) {
  return (
    <Dialog
      testID={props.overlayID}
      open
      onOpenChange={(event) => !event.open && props.onClose()}
      accessibilityLabel={props.title}
      animation="fade"
      backdropClass="bg-scrim/35"
      closeOnEscape
      class={`m-auto max-w-[92%] gap-0 rounded-2xl border border-border bg-card p-0 text-foreground shadow-lg ${props.class}`}
    >
      <View testID={props.testID} class="w-full">
        <View class="h-16 w-full flex-row items-center gap-3 px-6">
          <Text role="header" class="truncate min-w-0 flex-1 text-[20px] font-semibold text-foreground">
            {props.title}
          </Text>
          <IconButton testID={props.dismissID} label={tr("Close", "关闭")} icon={icons.close} onPress={props.onClose} />
        </View>
        <View class="px-7 pt-2.5 pb-7">{props.children}</View>
        <View class="w-full flex-row justify-end gap-2.5 px-7 pb-7">
          <Button testID={props.cancelID} variant="outline" onPress={props.onClose}>
            {tr("Cancel", "取消")}
          </Button>
          <Button testID={props.saveID} variant="primary" onPress={props.onSave}>
            {tr("Save", "保存")}
          </Button>
        </View>
      </View>
    </Dialog>
  );
}

function RenameComputer(props: { state: RemoteState; onClose: () => void }) {
  const draft = signal(props.state.deviceName);
  const save = () => {
    Remote.rename(draft());
    props.onClose();
  };
  return (
    <FormDialog
      testID="mobile-device-name-dialog"
      overlayID="mobile-device-name-overlay"
      dismissID="mobile-device-name-dismiss"
      cancelID="mobile-device-name-cancel"
      saveID="mobile-device-name-save"
      title={tr("Rename this computer", "重命名这台电脑")}
      class="w-[484px]"
      onClose={props.onClose}
      onSave={save}
    >
      <View class="gap-[9px]">
        <FieldLabel>{tr("Device name", "设备名称")}</FieldLabel>
        <Input
          testID="mobile-device-name-input"
          accessibilityLabel={tr("Device name", "设备名称")}
          value={draft()}
          autoFocus
          selectTextOnFocus
          maxLength={props.state.deviceNameMax}
          onChange={({ value }) => draft.set(value)}
          onSubmit={save}
          class={`${FIELD} border-input`}
        />
      </View>
    </FormDialog>
  );
}

function RouteDialog(props: { state: RemoteState; route?: Route; onClose: () => void }) {
  const name = signal(props.route?.name ?? "");
  const address = signal(props.route?.url ?? "");
  const error = signal<string | undefined>(undefined);
  let addressInput: InputRef | undefined;
  const save = async () => {
    const failed = await Remote.saveRoute(props.route?.id ?? null, name(), address());
    if (failed) error.set(failed);
    else props.onClose();
  };
  const message = () => {
    if (error() === "name") return tr("Enter a name for this route.", "请填写线路名称。");
    if (error() === "address") return tr("Enter a valid wss://host/v2/ws relay address.", "请填写有效的 wss://主机/v2/ws 中继地址。");
    return tr("This relay address is already in the list.", "该中继地址已存在于线路列表中。");
  };
  return (
    <FormDialog
      testID="route-dialog"
      overlayID="route-dialog-overlay"
      dismissID="route-dialog-dismiss"
      cancelID="route-cancel"
      saveID="route-save"
      title={props.route ? tr("Edit route", "编辑线路") : tr("Add route", "添加线路")}
      class="w-[504px]"
      onClose={props.onClose}
      onSave={() => void save()}
    >
      <View class="gap-[11px]">
        <FieldLabel>{tr("Name", "名称")}</FieldLabel>
        <Input
          testID="route-name-input"
          accessibilityLabel={tr("Route name", "线路名称")}
          value={name()}
          autoFocus
          maxLength={props.state.routeNameMax}
          placeholder={tr("e.g. Home relay", "例如：家里的中继")}
          onChange={({ value }) => {
            name.set(value);
            error.set(undefined);
          }}
          onSubmit={() => addressInput?.focus()}
          class={`${FIELD} ${error() === "name" ? "border-destructive" : "border-input"}`}
        />
        <View class="pt-3">
          <FieldLabel>{tr("Address", "地址")}</FieldLabel>
        </View>
        <Input
          ref={addressInput}
          testID="route-address-input"
          accessibilityLabel={tr("Route address", "线路地址")}
          value={address()}
          autoCorrect={false}
          autoCapitalize="none"
          placeholder="wss://relay.example.com/v2/ws"
          onChange={({ value }) => {
            address.set(value);
            error.set(undefined);
          }}
          onSubmit={() => void save()}
          class={`${FIELD} font-mono ${error() === "address" || error() === "duplicate" ? "border-destructive" : "border-input"}`}
        />
        <If
          when={error()}
          else={<Text class="text-[13px] leading-5 text-muted-foreground">{tr("Use the secure WebSocket address of your relay.", "请使用中继服务器的安全 WebSocket 地址。")}</Text>}
        >
          <Text testID="route-form-error" class="text-[13px] leading-5 text-destructive">{message()}</Text>
        </If>
      </View>
    </FormDialog>
  );
}

function Page(props: { state: RemoteState }) {
  const editor = signal<Editor | undefined>(undefined);
  const close = () => editor.set(undefined);
  const route = () => {
    const current = editor();
    return current?.kind === "route" ? current : undefined;
  };
  return (
    <View testID="remote-page" class="w-full min-w-0 flex-1">
      <PageHeader icon={icons.phone} title={tr("Remote connection", "远程连接")} />
      <Scroll testID="remote-scroll" class="min-h-0 w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6 pt-[31px] pb-8">
          <View class="w-full flex-row items-center gap-5">
            <View class="min-w-0 flex-1">
              <DeviceRow state={props.state} />
            </View>
            <ToolbarAction testID="mobile-device-name-edit" icon={icons.pencil} label={tr("Rename…", "重命名…")} onPress={() => editor.set({ kind: "rename" })} />
          </View>
          <View class="mt-[37px]">
            <PairCard state={props.state} />
          </View>
          <View class="mt-8">
            <Routes state={props.state} onEdit={(route) => editor.set({ kind: "route", route })} />
          </View>
          <View class="mt-10 gap-10">
            <Option
              testID="setting-lan-access"
              label={tr("LAN access", "局域网访问")}
              help={tr(
                "Allow paired phones to connect directly on this network. When on, Peno advertises this computer via mDNS and includes local addresses in new pairing codes.",
                "允许已配对的手机在当前网络内直连这台电脑。开启后，Peno 会通过 mDNS 广播这台电脑，并在新配对码中加入本地地址。",
              )}
              checked={props.state.lanAccess}
              onChange={(next) => Remote.setLanAccess(next)}
            />
            <Option
              testID="setting-prevent-sleep"
              label={tr("Keep computer awake", "保持电脑唤醒")}
              help={tr("Keep sessions reachable even when the display is off.", "即使屏幕关闭也能远程访问会话。")}
              checked={props.state.preventSleep}
              onChange={(next) => Remote.setPreventSleep(next)}
            />
          </View>
        </View>
      </Scroll>
      <If when={editor()?.kind === "rename"}>
        <RenameComputer state={props.state} onClose={close} />
      </If>
      <If when={route()}>{(current) => <RouteDialog state={props.state} route={current().route} onClose={close} />}</If>
    </View>
  );
}

export function RemotePage() {
  return <If when={remote()}>{(state) => <Page state={state()} />}</If>;
}
