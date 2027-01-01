import type { Metadata } from "next";
import type { ReactNode } from "react";
import Link from "next/link";
import { PageHeader, PageShell, Pill, SectionHeading } from "../components/ui";

const description =
  "How MJOLNIR Core's Windows releases are built and signed, who may approve a signed release, and how to report a problem with one.";

export const metadata: Metadata = {
  title: "Code signing policy | MJOLNIR Core",
  description,
  alternates: { canonical: "https://mjolnircore.com/code-signing" },
};

/**
 * False until the first release signed through SignPath has shipped. While it
 * is false the page says plainly that today's releases are unsigned, so the
 * policy can be public (the application needs it) without claiming a
 * signature nobody can find on the files.
 */
const SIGNING_LIVE = false;

const REPO = "https://github.com/devnull9090/mjolnir-core";

function Out({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link href={href} target="_blank" rel="noopener noreferrer" className="text-gold hover:underline">
      {children}
    </Link>
  );
}

export default function CodeSigningPage() {
  return (
    <PageShell width="4xl">
      <PageHeader
        eyebrow="Code signing policy"
        title="How our releases are signed"
        description="What a signature on a MJOLNIR Core file means, how the file was built, and who agreed to sign it."
      />

      <section className="mb-12">
        <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">
          <p className="text-base text-foreground">
            Free code signing provided by <Out href="https://about.signpath.io">SignPath.io</Out>, certificate by{" "}
            <Out href="https://signpath.org">SignPath Foundation</Out>.
          </p>
          {!SIGNING_LIVE && (
            <p>
              <Pill tone="gold">Being set up</Pill>{" "}
              <span className="ml-1">
                Signing is not live yet. Releases published so far have no Windows code signature; this page sets out
                the rules signed releases will follow, and it will say so here when the first one ships.
              </span>
            </p>
          )}
        </div>
      </section>

      <section className="mb-12 scroll-mt-28" id="what">
        <SectionHeading>What is signed</SectionHeading>
        <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">
          <p>Only files this project builds from its own source:</p>
          <ul className="list-disc space-y-1 pl-5">
            <li>the MJOLNIR Launcher and its installer;</li>
            <li>the native libraries inside our code mods (the <code>mjolnir_*.dll</code> files);</li>
            <li>the command-line tool and the companion tools the launcher installs.</li>
          </ul>
          <p>
            Software made by others that we redistribute, such as UE4SS, is not signed with this certificate. It
            ships as its makers published it and is listed on the <Link href="/credits" className="text-gold hover:underline">credits page</Link>.
            Maps, Forge packs and mods that other people publish on the Hub are theirs and are never signed by us.
          </p>
        </div>
      </section>

      <section className="mb-12 scroll-mt-28" id="build">
        <SectionHeading>How a signed file is made</SectionHeading>
        <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">
          <ul className="list-disc space-y-1 pl-5">
            <li>
              Every file we sign is built by GitHub Actions on GitHub-hosted runners from a tagged commit of the{" "}
              <Out href={REPO}>public repository</Out>. The workflows are in{" "}
              <Out href={`${REPO}/tree/main/.github/workflows`}>.github/workflows</Out>. Nothing built on a
              developer&apos;s computer is signed. Map packs are data, are made on one, and are not signed this way.
            </li>
            <li>
              The signing service checks that each file it is asked to sign came from such a build of this
              repository.
            </li>
            <li>Each signing request is approved by hand by an approver named below before a file is signed.</li>
            <li>
              Separately, the launcher checks an Ed25519 signature made with this project&apos;s own keys before it
              installs the code mods, the runtime or an update to itself. That check works today and stays.
            </li>
          </ul>
        </div>
      </section>

      <section className="mb-12 scroll-mt-28" id="team">
        <SectionHeading>Who does what</SectionHeading>
        <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">
          <ul className="list-disc space-y-1 pl-5">
            <li>
              <span className="font-semibold text-foreground">Committers and reviewers: </span>
              <Out href="https://github.com/devnull9090">devnull9090</Out>. Changes from anyone else arrive as
              pull requests and are reviewed by a committer before they are merged.
            </li>
            <li>
              <span className="font-semibold text-foreground">Approvers: </span>
              <Out href="https://github.com/devnull9090">devnull9090</Out>.
            </li>
          </ul>
          <p>
            Everyone with these roles uses multi-factor authentication for both the source repository and the
            signing service.
          </p>
        </div>
      </section>

      <section className="mb-12 scroll-mt-28" id="changes">
        <SectionHeading>What it changes on your PC, and how to remove it</SectionHeading>
        <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">
          <p>
            The launcher installs for your Windows account only and registers <code>mjolnir://</code> links. When you
            install the mods it puts UE4SS, our mods and any maps you choose in the Halo Campaign Evolved folder, where
            they run inside the game. It also writes one Unreal Engine setting to your user folder, so the game keeps its
            shaders between launches. <span className="font-semibold text-foreground">Keep shaders between launches</span>{" "}
            in the launcher&apos;s settings turns that off.
          </p>
          <p>
            To remove everything, first remove the maps under My Mods and any companion tools under Tools in the launcher. Then press{" "}
            <span className="font-semibold text-foreground">Uninstall Mods</span> in its settings, and uninstall
            MJOLNIR-Launcher in Windows Settings, under Installed apps.
          </p>
        </div>
      </section>

      <section className="mb-12 scroll-mt-28" id="privacy">
        <SectionHeading>Privacy</SectionHeading>
        <p className="max-w-3xl text-sm leading-6 text-text-muted">
          The launcher and the mods talk to the MJOLNIR Hub and a few other services. What they send, when, and
          how to turn it off is set out in the{" "}
          <Link href="/privacy" className="text-gold hover:underline">
            privacy policy
          </Link>
          .
        </p>
      </section>

      <section className="scroll-mt-28" id="report">
        <SectionHeading>Report a problem with a signed file</SectionHeading>
        <p className="max-w-3xl text-sm leading-6 text-text-muted">
          If a file signed for MJOLNIR Core misbehaves, or you think one was signed against this policy,{" "}
          <Out href={`${REPO}/issues`}>open an issue</Out>, or for anything sensitive use{" "}
          <Out href={`${REPO}/security/advisories/new`}>a private security report</Out>. You can also write to
          SignPath Foundation at <Out href="mailto:support@signpath.io">support@signpath.io</Out>.
        </p>
      </section>
    </PageShell>
  );
}
