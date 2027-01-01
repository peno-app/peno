import { computed, effect, signal, Text, View } from "nsh";
import { tr } from "../../lib/i18n";
import { TextField, FieldLabel, HelpText, SectionDescription, SectionTitle } from "../../ui";
import { Settings, type SettingsState } from "./store";

/** Proxy settings. Drafts stay editable after a validation error. */
export function AdvancedTab(props: { state: SettingsState }) {
  const proxy = signal(props.state.httpProxy);
  const bypass = signal(props.state.httpProxyBypass);
  const error = signal<string>();
  // Memos, so other settings changing never replaces a draft.
  const savedProxy = computed(() => props.state.httpProxy);
  const savedBypass = computed(() => props.state.httpProxyBypass);
  effect(() => {
    proxy.set(savedProxy());
    error.set(undefined);
  });
  effect(() => bypass.set(savedBypass()));

  const applyProxy = async () => {
    const draft = proxy();
    try {
      await Settings.setHttpProxy(draft);
      error.set(undefined);
      proxy.set(Settings.normalizeHttpProxy(draft));
    } catch (failure) {
      error.set(failure instanceof Error ? failure.message : String(failure));
    }
  };
  const applyBypass = async () => bypass.set(await Settings.setHttpProxyBypass(bypass()));

  return (
    <View class="w-full pt-[34px]">
      <SectionTitle>{tr("Network", "网络")}</SectionTitle>
      <View class="mt-[13px]">
        <SectionDescription>
          {tr(
            "Use a proxy for agent connections and usage requests. Leave the field empty to use the system settings.",
            "为智能体连接和用量请求设置代理。留空则使用系统设置。",
          )}
        </SectionDescription>
      </View>
      <View class="mt-10 gap-[13px]">
        <FieldLabel>{tr("HTTP proxy", "HTTP 代理")}</FieldLabel>
        <TextField
          testID="http-proxy-input"
          label={tr("HTTP proxy", "HTTP 代理")}
          value={proxy()}
          placeholder="http://127.0.0.1:8080"
          invalid={error() !== undefined}
          onChange={(value) => {
            proxy.set(value);
            error.set(undefined);
          }}
          onCommit={applyProxy}
        />
        <If
          when={error()}
          else={<HelpText>{tr("Supported protocols: HTTP, HTTPS and SOCKS.", "支持 HTTP、HTTPS 和 SOCKS 协议。")}</HelpText>}
        >
          {(message) => (
            <Text testID="http-proxy-error" class="text-[13px] leading-5 text-destructive">
              {message()}
            </Text>
          )}
        </If>
      </View>
      <View class="mt-10 gap-[13px]">
        <FieldLabel>{tr("Proxy bypass rules", "代理绕过规则")}</FieldLabel>
        <TextField
          testID="http-proxy-bypass-input"
          label={tr("Proxy bypass rules", "代理绕过规则")}
          value={bypass()}
          placeholder="localhost, 127.0.0.1, .internal"
          onChange={bypass.set}
          onCommit={applyBypass}
        />
        <HelpText>
          {tr(
            "Separate hosts with commas or semicolons. Loopback connections always bypass the proxy.",
            "用逗号或分号分隔主机名。本机回环连接始终绕过代理。",
          )}
        </HelpText>
      </View>
    </View>
  );
}
