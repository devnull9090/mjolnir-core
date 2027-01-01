import type { Metadata } from "next";
import type { ReactNode } from "react";
import Link from "next/link";
import { PageHeader, PageShell, SectionHeading } from "../components/ui";

const description =
  "What the MJOLNIR launcher, the in-game mods and this website send and store, when they do it, who can see it, and how to turn it off.";

export const metadata: Metadata = {
  title: "Privacy policy | MJOLNIR Core",
  description,
  alternates: { canonical: "https://mjolnircore.com/privacy" },
};

const UPDATED = "31 December 2026";
const REPO = "https://github.com/devnull9090/mjolnir-core";
const DISCORD = "https://discord.gg/9gxYZsByW9";

function Out({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link href={href} target="_blank" rel="noopener noreferrer" className="text-gold hover:underline">
      {children}
    </Link>
  );
}

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="mb-12 scroll-mt-28" id={id}>
      <SectionHeading>{title}</SectionHeading>
      <div className="max-w-3xl space-y-3 text-sm leading-6 text-text-muted">{children}</div>
    </section>
  );
}

function Items({ children }: { children: ReactNode }) {
  return <ul className="list-disc space-y-1.5 pl-5">{children}</ul>;
}

function B({ children }: { children: ReactNode }) {
  return <span className="font-semibold text-foreground">{children}</span>;
}

const SECTIONS = [
  ["short", "The short version"],
  ["account", "Your account"],
  ["launcher", "The launcher"],
  ["playing", "Playing multiplayer"],
  ["choose", "Things you choose to send"],
  ["website", "This website"],
  ["others", "Other services involved"],
  ["keeping", "How long we keep things"],
  ["control", "Your choices"],
  ["contact", "Contact and changes"],
] as const;

export default function PrivacyPage() {
  return (
    <PageShell width="4xl">
      <PageHeader
        eyebrow="Privacy policy"
        title="What we send, store and show"
        description="MJOLNIR Core is a community project. This page lists what its launcher, mods and website do with information about you."
      />
      <p className="-mt-4 mb-8 text-xs text-text-dim">Last updated {UPDATED}.</p>

      <nav aria-label="Sections" className="mb-10 flex flex-wrap gap-2">
        {SECTIONS.map(([id, title]) => (
          <Link
            key={id}
            href={`#${id}`}
            className="rounded-full border border-border-bright px-3 py-1.5 text-sm text-text-muted hover:border-gold/40 hover:text-foreground transition-colors"
          >
            {title}
          </Link>
        ))}
      </nav>

      <Section id="short" title="The short version">
        <Items>
          <li>We do not sell information about you, and there is no advertising in the launcher, the mods or this site.</li>
          <li>You can install the launcher and play without an account. Signing in is what lets you list a game, appear on leaderboards, publish, and send us reports.</li>
          <li>
            <B>A game you host is public unless you make it private.</B> A public game is listed on this site with
            a live scoreboard, and afterwards its result, its players&apos; in-game names and its chat are
            published as a match report.
          </li>
          <li>Chat from private games is not published, but the host&apos;s game still sends it to us so moderators can act on reports.</li>
          <li>Crash reports, developer logs, films, looks and benchmarks are sent only when you choose to send them.</li>
          <li>You can ask us to delete your account. There is no button for it yet, so we do it by hand; see <Link href="#control" className="text-gold hover:underline">your choices</Link>.</li>
        </Items>
      </Section>

      <Section id="account" title="Your account">
        <p>
          You sign in with Discord. We ask Discord only to identify you, so we never receive your email
          address or your Discord password.
        </p>
        <Items>
          <li><B>What we store:</B> your Discord ID, username and avatar, a display name, and when you joined and last signed in. These are refreshed each time you sign in.</li>
          <li><B>What others see:</B> your profile page shows your Discord username, display name, avatar, join date, activity counts, and any bio and social links you add.</li>
          <li><B>Cookies:</B> a sign-in cookie that lasts 7 days, and a short one used for 10 minutes while you sign in.</li>
          <li><B>Keys:</B> the launcher and tools sign in with a key you approve on this site. We store a hash of it, its name, what it may do and when it was last used. Keys expire after 180 days (90 if they can publish). Signing out of the launcher removes the key from your PC but does not cancel it; cancel it on your <Link href="/account/keys" className="text-gold hover:underline">keys page</Link>.</li>
          <li><B>The tag editor</B> registers a signing key when you publish from it, labelled with your computer&apos;s name.</li>
        </Items>
      </Section>

      <Section id="launcher" title="The launcher">
        <p>The launcher contains no analytics or tracking code. On its own it contacts our servers to:</p>
        <Items>
          <li><B>Check for updates</B> to itself, the runtime, mods, maps and tools: at start, about hourly, and when you return to its window. These requests carry the launcher&apos;s version. This cannot be turned off.</li>
          <li><B>Show the list of games</B> being hosted, refreshed about every 30 seconds while its window is visible.</li>
          <li><B>Download what you install</B> from <code>releases.mjolnircore.com</code> and <code>user-content.mjolnircore.com</code>. Signed in, we record once that your account downloaded a given mod release; signed out, we only add to a count.</li>
          <li><B>Check installed mods against each other</B> for known conflicts, by sending the list of mod releases you have enabled. Your account is not attached.</li>
        </Items>
        <p>As with any web request, our servers see your IP address when the launcher connects.</p>
      </Section>

      <Section id="playing" title="Playing multiplayer">
        <p>
          The game&apos;s own networking and voice chat are run by Microsoft (PlayFab), Steam and Xbox, under
          their terms. Voice never passes through or is recorded by our servers. What follows is what MJOLNIR
          adds.
        </p>
        <Items>
          <li>
            <B>Hosting a public game.</B> Unless you choose a private game, hosting lists it here: its name, map,
            game type, player counts, your platform (Steam or Game Pass) and your host name, with a scoreboard of
            every player&apos;s in-game name, team and score updated every 30 seconds. We also store the
            approximate location of the host (country, nearest Cloudflare data centre and coordinates derived
            from the IP address) to estimate ping; the country and data centre are shown, the coordinates are
            not. The details needed to connect are given only to signed-in players who join.
          </li>
          <li>
            <B>Match reports.</B> When a public match ends, the host&apos;s game sends its result: each
            player&apos;s in-game name, team, score, kills, assists, deaths and objectives, and a timeline of
            events with weapons and positions on the map. It is published on match, player and leaderboard
            pages. This includes players who have no account here. Private matches are not reported.
          </li>
          <li>
            <B>Chat.</B> Before you can use the in-game chat you accept its rules, which say it is recorded. The
            host&apos;s game sends each line with your in-game name, account, team and the time. Chat from
            public matches is shown on the match page. Chat from private matches is visible only to moderators.
          </li>
          <li>
            <B>Your identity in a match.</B> While you play signed in, your game tells us your current in-game
            name every few minutes so results can be matched to your account, and the other players in your
            session receive your account ID, display name and the number of reports made against you.
          </li>
          <li><B>Join codes and share links</B> create a short-lived entry for the game; wrong guesses are counted by IP address to stop guessing.</li>
          <li><B>Reports and blocks.</B> If you report a player we store who reported whom, the reason, your description and the match. The number of reports against a player is public. Players you mute in voice are remembered on your account until you unmute them.</li>
          <li><B>Discord Rich Presence.</B> If Discord is running on your PC, the game tells it your map, mode, score and party size, and for public games a way for friends to join. That goes to your own Discord app, not to us. Turn it off in Discord&apos;s activity settings.</li>
          <li><B>Other players.</B> The game normally connects players through Microsoft&apos;s relays. On the same local network, and possibly in other cases, players connect directly and can see each other&apos;s IP addresses.</li>
        </Items>
      </Section>

      <Section id="choose" title="Things you choose to send">
        <p>None of these happen unless you start them, and all need you to be signed in.</p>
        <Items>
          <li>
            <B>Crash reports.</B> The launcher finds crashes on your PC and asks before sending one. A report
            has the crash details, the game build, map and mode, the launcher version, a small memory dump, the
            UE4SS log, graphics breadcrumb files and your list of mods. Your Windows user name and the
            machine and login fields are blanked first. We may ask for the full memory dump, which is sent only
            if you agree again; it can contain your in-game name and what was on screen. Only project admins can
            read crash reports.
          </li>
          <li>
            <B>Developer logs.</B> You see the list of files before it goes: the mod and game logs, your mod
            list, your last match and a note you write, with the time and your time zone. Windows user names are
            masked, but logs do contain Steam or Xbox IDs, lobby IDs and other players&apos; names. Only project
            admins can read them, and they receive an email saying a report arrived with your display name and
            note.
          </li>
          <li>
            <B>Films.</B> Recordings stay on your PC unless you share one, or turn on automatic upload of public
            matches (off by default). A shared film can be downloaded by anyone and contains the match as it
            was played, including player names. The recorder&apos;s computer and login names are blanked.
          </li>
          <li><B>Looks and pictures.</B> A look you publish, its name and any pictures. Embedded metadata, such as location, is stripped from pictures.</li>
          <li><B>Benchmarks.</B> The <code>/bench</code> command sends your graphics card, processor, resolution, graphics settings and timings with your account. Only project admins can read them.</li>
          <li><B>Mods, maps, comments, ratings and reports</B> you publish on this site are stored with your account and, apart from reports, shown publicly.</li>
        </Items>
      </Section>

      <Section id="website" title="This website">
        <Items>
          <li><B>Analytics.</B> This site may load Google Analytics, which sets its own cookies and tells Google which pages were visited. The launcher and the mods do not.</li>
          <li><B>IP addresses.</B> We keep IP addresses for about a week for a few limits and counts: starting a launcher sign-in, counting views of a page or picture once per visitor, wrong join codes, and look lookups.</li>
          <li><B>Search.</B> What you type into the documentation search is processed by Cloudflare&apos;s AI services to find matching pages. It is not linked to your account.</li>
          <li><B>Other sites&apos; files.</B> The API reference page loads a script from jsDelivr. Player avatars are fetched from Discord by our server, so your browser does not contact Discord to show them.</li>
        </Items>
      </Section>

      <Section id="others" title="Other services involved">
        <Items>
          <li><B>Cloudflare</B> hosts this site, its database and its files, and works out the approximate location of a connection.</li>
          <li><B>Discord</B> signs you in, and its app on your PC shows Rich Presence.</li>
          <li><B>GitHub</B> hosts the source code, the issue tracker and the command-line tool&apos;s downloads.</li>
          <li><B>Google</B> provides website analytics where enabled.</li>
          <li><B>Microsoft, Steam and Xbox</B> run the game&apos;s own accounts, networking and voice. The game also has its own crash reporter, which MJOLNIR leaves as it is. What the game itself sends is covered by their policies, not this one.</li>
          <li><B>SignPath</B> signs our releases; it receives our files, not information about you.</li>
        </Items>
      </Section>

      <Section id="keeping" title="How long we keep things">
        <Items>
          <li><B>Game listings:</B> hidden 90 seconds after the host stops, removed within about 10 minutes.</li>
          <li><B>Join tickets and private rooms:</B> 15 minutes.</li>
          <li><B>Crash reports, developer logs and shared films:</B> about 90 days. Old ones are cleared when new ones arrive, so one can outlast 90 days when it is quiet.</li>
          <li><B>IP addresses for limits and counts:</B> about 7 days, cleared the same way.</li>
          <li><B>Match reports, chat logs, player reports, bans, benchmarks, download records and what you publish:</B> kept until removed.</li>
          <li><B>Deleted comments</B> have their text blanked. Deleted pictures and looks are removed. A withdrawn mod release is hidden, not erased.</li>
        </Items>
      </Section>

      <Section id="control" title="Your choices">
        <Items>
          <li><B>Play without an account</B> and none of the account features send anything about you.</li>
          <li><B>Host a private game</B> (PRIVATE GAME, the host menu, or <code>/private</code>) to keep it off the public list and leaderboards. The choice lasts for that session.</li>
          <li><B>Decline a crash report or log upload;</B> nothing is sent.</li>
          <li><B>Edit or clear</B> your bio and links, delete your comments, pictures and looks, and cancel keys from your <Link href="/account" className="text-gold hover:underline">account page</Link>.</li>
          <li>
            <B>Ask us to delete your account, or for a copy of your data.</B> Message a project admin on{" "}
            <Out href={DISCORD}>Discord</Out> from the account concerned. Match results and chat are part of other
            players&apos; games, so those stay without your name. If an account was used for cheating, scamming or
            similar abuse, we keep what identifies it and its moderation record to stop it coming back. If you have no
            account and your in-game name appears in a match report, ask the same way.
          </li>
        </Items>
      </Section>

      <Section id="contact" title="Contact and changes">
        <p>
          MJOLNIR Core is run by volunteers, not a company. Reach us on <Out href={DISCORD}>Discord</Out> or by{" "}
          <Out href={`${REPO}/issues`}>opening an issue</Out>; please do not put personal details in a public
          issue. The code that does everything described here is public in the{" "}
          <Out href={REPO}>source repository</Out>.
        </p>
        <p>
          When this policy changes we update the date at the top, and the history of this page is in the
          repository. It is not written for children, and the project is not directed at anyone under 13.
        </p>
      </Section>
    </PageShell>
  );
}
