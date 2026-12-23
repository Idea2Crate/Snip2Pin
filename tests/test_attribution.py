import unittest
from unittest.mock import patch

from hooks.check_attribution import check, credits


class AttributionTests(unittest.TestCase):
    def test_human_coauthors_do_not_replace_the_ai_declaration(self):
        human = "Co-authored-by: Jane Doe <jane@example.org>"
        agent = "Co-authored-by: Tool Name (Model 1) <agent@example.org>"
        self.assertEqual(credits("PR", f"{human}\n{agent}"), {agent})
        self.assertEqual(credits("PR", f"{human}\nAI-Assisted: no"), set())
        no_model = agent.replace("Model 1", " ")
        for invalid in ("", human, no_model, f"{agent}\nAI-Assisted: no"):
            with self.subTest(invalid=invalid), self.assertRaises(SystemExit):
                credits("PR", invalid)

    def test_dependabot_must_explicitly_declare_no_ai(self):
        signoff = "Signed-off-by: dependabot[bot] <support@github.com>"
        title = "ci(deps): [AI-Assisted: no] bump actions/setup-node"
        for subject in (title, "chore(deps): [AI-Assisted: no] bump the compatible group (#67)"):
            self.assertEqual(credits("commit", signoff, title=subject, dependabot=True), set())
        agent = "Co-authored-by: Tool (Model) <agent@example.org>"
        for subject, trailers, bot in (
            (title, signoff, False),
            ("ci(deps): bump actions/setup-node", signoff, True),
            ("ci(deps): example [AI-Assisted: no]", "", True),
            (title, agent, True),
        ):
            with self.subTest(title=subject, bot=bot), self.assertRaises(SystemExit):
                credits("PR", trailers, title=subject, dependabot=bot)

    def test_git_email_alone_cannot_enable_bot_titles_in_a_pull_request(self):
        title = "ci(deps): [AI-Assisted: no] bump actions/setup-node"
        history = f"abc1234\n49699333+dependabot[bot]@users.noreply.github.com\n{title}\n\0"
        pr = {
            "title": title, "body": "", "user": {"login": "dependabot[bot]"},
            "base": {"sha": "base"}, "head": {"sha": "head"},
        }

        def git(args, **kwargs):
            return {"log": history, "interpret-trailers": ""}[args[1]]

        with patch("subprocess.check_output", side_effect=git):
            check({"pull_request": pr})
            check({"before": "base", "after": "squash"})
            pr["user"]["login"] = "contributor"
            with self.assertRaisesRegex(SystemExit, "abc1234"):
                check({"pull_request": pr})
