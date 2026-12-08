import { Box, Text } from "ink";
import Gradient from "ink-gradient";
import { createElement, type ReactElement } from "react";

export type AuthMode = "login" | "register";
export type AuthStep = "choice" | "username" | "password";

export interface AuthFormState {
  mode: AuthMode;
  step: AuthStep;
  username: string;
  password: string;
  error: string | null;
  busy: boolean;
}

export const initialAuthForm: AuthFormState = {
  mode: "login",
  step: "choice",
  username: "",
  password: "",
  error: null,
  busy: false,
};

type AuthScreenProps = Readonly<{ form: AuthFormState }>;
type GradientTitleProps = Readonly<{
  name: "teen";
  children?: ReactElement;
}>;

const GradientTitle = Gradient as unknown as (
  props: GradientTitleProps,
) => ReactElement;

export function AuthScreen({ form }: AuthScreenProps): ReactElement {
  const choiceSuffix = form.step === "choice" ? "_" : form.mode;
  const usernameSuffix = form.step === "username" ? "_" : "";
  const passwordSuffix = form.step === "password" ? "_" : "";
  return createElement(
    Box,
    {
      alignSelf: "center",
      borderColor: "cyan",
      borderStyle: "round",
      flexDirection: "column",
      paddingX: 2,
      paddingY: 1,
    },
    createElement(
      GradientTitle,
      { name: "teen" },
      createElement(Text, { bold: true }, "Terminal United"),
    ),
    createElement(Text, { color: "gray" }, "Casual social terminal MMO"),
    createElement(
      Box,
      { marginTop: 1, flexDirection: "column" },
      createElement(
        Text,
        { color: form.step === "choice" ? "yellow" : "gray" },
        `[L]ogin or [R]egister? ${choiceSuffix}`,
      ),
      createElement(
        Text,
        { color: form.step === "username" ? "yellow" : "white" },
        `Username: ${form.username}${usernameSuffix}`,
      ),
      createElement(
        Text,
        { color: form.step === "password" ? "yellow" : "white" },
        `Password: ${"*".repeat(form.password.length)}${passwordSuffix}`,
      ),
    ),
    createElement(
      Box,
      { marginTop: 1, flexDirection: "column" },
      form.busy
        ? createElement(Text, { color: "cyan" }, "Signing in...")
        : null,
      form.error ? createElement(Text, { color: "red" }, form.error) : null,
      createElement(Text, { color: "gray" }, "Esc goes back. Ctrl+C quits."),
    ),
  );
}
