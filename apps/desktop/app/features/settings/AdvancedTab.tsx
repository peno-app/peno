import { t } from "nsh/i18n";
import { computed, effect, signal, Text, View } from "nsh";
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
      <SectionTitle>{t("network_ba64b0")}</SectionTitle>
      <View class="mt-[13px]">
        <SectionDescription>
          {t("use_a_proxy_for_agent_connections_and_usage_requ_98bd2d")}
        </SectionDescription>
      </View>
      <View class="mt-10 gap-[13px]">
        <FieldLabel>{t("http_proxy_f713a1")}</FieldLabel>
        <TextField
          testID="http-proxy-input"
          label={t("http_proxy_f713a1")}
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
          else={<HelpText>{t("supported_protocols_http_https_and_socks_6e6006")}</HelpText>}
        >
          {(message) => (
            <Text testID="http-proxy-error" class="text-[13px] leading-5 text-destructive">
              {message()}
            </Text>
          )}
        </If>
      </View>
      <View class="mt-10 gap-[13px]">
        <FieldLabel>{t("proxy_bypass_rules_11c757")}</FieldLabel>
        <TextField
          testID="http-proxy-bypass-input"
          label={t("proxy_bypass_rules_11c757")}
          value={bypass()}
          placeholder="localhost, 127.0.0.1, .internal"
          onChange={bypass.set}
          onCommit={applyBypass}
        />
        <HelpText>
          {t("separate_hosts_with_commas_or_semicolons_loopbac_e89ec0")}
        </HelpText>
      </View>
    </View>
  );
}
