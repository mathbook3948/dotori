using System;
using System.Windows.Forms;

public static class DotoriWindow
{
    [STAThread]
    public static void Main(string[] args)
    {
        var normal = args.Length > 1 && Array.IndexOf(args, "normal", 1) >= 0;
        var form = new Form
        {
            Text = args[0],
            Width = 420,
            Height = 360,
            StartPosition = FormStartPosition.Manual,
            Location = new System.Drawing.Point(80, 80),
            TopMost = !normal,
        };
        var heading = new Label { Text = "Sign in to continue", AutoSize = true, Top = 10, Left = 10 };
        var email = new TextBox { AccessibleName = "Email", Top = 40, Left = 10, Width = 300 };
        var password = new TextBox
        {
            AccessibleName = "Password",
            UseSystemPasswordChar = true,
            Text = "hunter2",
            Top = 70,
            Left = 10,
            Width = 300,
        };
        email.KeyDown += (sender, e) =>
        {
            if (e.KeyCode == Keys.Enter)
            {
                heading.Text = "Enter was pressed in " + email.Text;
            }
        };
        var next = new Button { Text = "Next", Top = 110, Left = 10 };
        next.Click += (sender, e) => heading.Text = "Next was pressed";
        var chats = new ListBox { AccessibleName = "Chats", Top = 150, Left = 10, Width = 300, Height = 60 };
        chats.Items.AddRange(new object[] { "Book club", "Work" });
        chats.MouseDown += (sender, e) => heading.Text = e.Clicks == 2 ? chats.SelectedItem + " was opened" : chats.SelectedItem + " got " + e.Clicks + " click";
        var send = new Drawn { Text = "Send", Top = 220, Left = 10, Width = 80, Height = 28 };
        send.Clicked += (sender, e) => heading.Text = "Send was clicked";
        var spot = new Panel { BackColor = System.Drawing.Color.Magenta, Top = 220, Left = 200, Width = 60, Height = 28 };
        spot.MouseDown += (sender, e) => heading.Text = "The spot got " + e.Clicks + " click";
        form.Controls.AddRange(new Control[] { heading, email, password, next, chats, send, spot });
        form.Shown += (sender, e) => form.Activate();
        for (int i = 1; i < args.Length; i++)
        {
            int stall;
            if (int.TryParse(args[i], out stall))
            {
                form.Shown += (sender, e) =>
                {
                    System.IO.File.WriteAllText(System.IO.Path.Combine(System.IO.Path.GetTempPath(), args[0] + ".stalled"), "");
                    System.Threading.Thread.Sleep(stall);
                };
            }
        }
        var timer = new Timer { Interval = 60000 };
        timer.Tick += (sender, e) => form.Close();
        timer.Start();
        Application.Run(form);
    }
}

// A button an app draws itself, as KakaoTalk does: its accessibility object reads as a button
// and answers the default action without doing anything, so only a real click reaches it. Like
// many such buttons it takes the click when the button goes up only while the pointer is still
// over it, read from where the pointer is then rather than from the message.
public class Drawn : Control
{
    public event EventHandler Clicked;

    protected override void OnMouseUp(MouseEventArgs e)
    {
        base.OnMouseUp(e);
        if (Clicked != null && ClientRectangle.Contains(PointToClient(Control.MousePosition)))
        {
            Clicked(this, EventArgs.Empty);
        }
    }

    protected override AccessibleObject CreateAccessibilityInstance()
    {
        return new Quiet(this);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        e.Graphics.DrawString(Text, Font, System.Drawing.Brushes.Black, 4, 4);
    }

    private class Quiet : Control.ControlAccessibleObject
    {
        public Quiet(Control owner) : base(owner) { }

        public override AccessibleRole Role { get { return AccessibleRole.PushButton; } }

        public override string Name { get { return Owner.Text; } }

        public override string DefaultAction { get { return "Press"; } }

        public override void DoDefaultAction() { }
    }
}
