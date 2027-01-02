import { t } from "nsh/i18n";
import { Image, Scroll, signal, Text, View, type InputRef, type JSX } from "nsh";
import { Dialog, Input, Radio, RadioGroup } from "nsh/base";
import { Remote, type PairedDevice, type RemoteState, type Route } from "peno/native";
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
  return <ToolbarAction testID="share-start" icon={icons.qr} label={t("generate_pairing_code_f94542")} primary onPress={() => Remote.start()} />;
}

function CancelButton() {
  return (
    <Button testID="share-stop" variant="outline" onPress={() => Remote.stop()}>
      {t("cancel_bd576c")}
    </Button>
  );
}

function ScanPanel(props: { state: RemoteState }) {
  const label = () => {
    if (props.state.phase === "copied") return t("pairing_code_copied_ef6fc4");
    if (props.state.phase === "copyFailed") return t("copy_blocked_a01c04");
    return t("waiting_for_scan_e3a9a9");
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
              {t("qr_unavailable_copy_the_pairing_code_instead_579fd5")}
            </Text>
          }
        >
          {(svg) => (
            <Image
              src={`data:image/svg+xml;utf8,${encodeURIComponent(svg())}`}
              accessibilityLabel={t("pairing_qr_code_9a668e")}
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
            label={props.state.phase === "copied" ? t("copied_2e84b8") : t("copy_pairing_code_f9abb8")}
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
        <SectionTitle>{t("compare_with_your_phone_c27723")}</SectionTitle>
      </View>
      <Text testID="share-code" class="font-mono text-[33px] font-semibold text-foreground">
        {props.state.code}
      </Text>
      <StatusText>{props.state.status}</StatusText>
      <View class="flex-row gap-2.5">
        <ToolbarAction testID="share-allow" icon={icons.check} label={t("codes_match_allow_96ef85")} primary onPress={() => Remote.confirm()} />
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
          {props.state.expired ? t("pairing_code_expired_443524") : t("connection_failed_b4005d")}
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
                label={action(t("set_alias_304faa"))}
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
              accessibilityLabel={t("phone_alias_28ae27")}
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
              {t("save_82522e")}
            </Button>
            <Button size="sm" onPress={() => editing.set(false)}>
              {t("cancel_bd576c")}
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
          accessibilityLabel={action(t("re_pair_639794"))}
          disabled={props.state.busy}
          onPress={() => Remote.start()}
        >
          {t("re_pair_639794")}
        </Button>
      </If>
      <If when={props.device.retry}>
        <Button
          testID={`share-device-retry-${id()}`}
          variant="outline"
          size="sm"
          accessibilityLabel={action(t("retry_56a418"))}
          onPress={() => Remote.retry(id())}
        >
          {t("retry_56a418")}
        </Button>
      </If>
      <Button
        testID={`share-device-disconnect-${id()}`}
        variant="outline"
        size="sm"
        accessibilityLabel={action(t("unpair_fd8848"))}
        onPress={() => Remote.unpair(id())}
      >
        {t("unpair_fd8848")}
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
      <SectionTitle>{t("pair_a_phone_8ce782")}</SectionTitle>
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
  const name = () => props.route?.name ?? t("peno_official_relay_c177f0");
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
          {props.route?.url ?? t("default_c6bdc5")}
        </Text>
      </Radio>
      <If when={props.route}>
        {(route) => (
          <View class="shrink-0 flex-row items-center gap-2">
            <IconButton
              testID={`route-edit-${route().id}`}
              label={`${t("edit_route_59937d")} ${route().name}`}
              icon={icons.pencil}
              disabled={props.state.busy}
              onPress={() => props.onEdit(route())}
            />
            <IconButton
              testID={`route-delete-${route().id}`}
              label={`${t("delete_route_9285e6")} ${route().name}`}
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
        <SectionTitle>{t("connection_route_797f3f")}</SectionTitle>
        <ToolbarAction testID="route-add" icon={icons.plus} label={t("add_route_148ac7")} disabled={props.state.busy} onPress={() => props.onEdit()} />
      </View>
      <Description>
        {t("new_pairing_codes_include_the_selected_route_lan_95a8a5")}
      </Description>
      <RadioGroup axis="vertical" accessibilityLabel={t("connection_route_797f3f")} class="w-full flex-col">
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
          <IconButton testID={props.dismissID} label={t("close_59a26f")} icon={icons.close} onPress={props.onClose} />
        </View>
        <View class="px-7 pt-2.5 pb-7">{props.children}</View>
        <View class="w-full flex-row justify-end gap-2.5 px-7 pb-7">
          <Button testID={props.cancelID} variant="outline" onPress={props.onClose}>
            {t("cancel_bd576c")}
          </Button>
          <Button testID={props.saveID} variant="primary" onPress={props.onSave}>
            {t("save_82522e")}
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
      title={t("rename_this_computer_5e0288")}
      class="w-[484px]"
      onClose={props.onClose}
      onSave={save}
    >
      <View class="gap-[9px]">
        <FieldLabel>{t("device_name_4b1d71")}</FieldLabel>
        <Input
          testID="mobile-device-name-input"
          accessibilityLabel={t("device_name_4b1d71")}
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
    if (error() === "name") return t("enter_a_name_for_this_route_40e2e2");
    if (error() === "address") return t("enter_a_valid_wss_host_v2_ws_relay_address_800c85");
    return t("this_relay_address_is_already_in_the_list_b44f57");
  };
  return (
    <FormDialog
      testID="route-dialog"
      overlayID="route-dialog-overlay"
      dismissID="route-dialog-dismiss"
      cancelID="route-cancel"
      saveID="route-save"
      title={props.route ? t("edit_route_59937d") : t("add_route_2bca2c")}
      class="w-[504px]"
      onClose={props.onClose}
      onSave={() => void save()}
    >
      <View class="gap-[11px]">
        <FieldLabel>{t("name_4406f4")}</FieldLabel>
        <Input
          testID="route-name-input"
          accessibilityLabel={t("route_name_e89ead")}
          value={name()}
          autoFocus
          maxLength={props.state.routeNameMax}
          placeholder={t("e_g_home_relay_a96333")}
          onChange={({ value }) => {
            name.set(value);
            error.set(undefined);
          }}
          onSubmit={() => addressInput?.focus()}
          class={`${FIELD} ${error() === "name" ? "border-destructive" : "border-input"}`}
        />
        <View class="pt-3">
          <FieldLabel>{t("address_ef2679")}</FieldLabel>
        </View>
        <Input
          ref={addressInput}
          testID="route-address-input"
          accessibilityLabel={t("route_address_0fadac")}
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
          else={<Text class="text-[13px] leading-5 text-muted-foreground">{t("use_the_secure_websocket_address_of_your_relay_fae03c")}</Text>}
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
      <PageHeader icon={icons.phone} title={t("remote_connection_259671")} />
      <Scroll testID="remote-scroll" class="min-h-0 w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6 pt-[31px] pb-8">
          <View class="w-full flex-row items-center gap-5">
            <View class="min-w-0 flex-1">
              <DeviceRow state={props.state} />
            </View>
            <ToolbarAction testID="mobile-device-name-edit" icon={icons.pencil} label={t("rename_9762d7")} onPress={() => editor.set({ kind: "rename" })} />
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
              label={t("lan_access_fbf5cb")}
              help={t("allow_paired_phones_to_connect_directly_on_this__74c3b3")}
              checked={props.state.lanAccess}
              onChange={(next) => Remote.setLanAccess(next)}
            />
            <Option
              testID="setting-prevent-sleep"
              label={t("keep_computer_awake_50047f")}
              help={t("keep_sessions_reachable_even_when_the_display_is_0648eb")}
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
