using System;
using System.Windows.Forms;

public static class DotoriWindow
{
    [STAThread]
    public static void Main(string[] args)
    {
        var form = new Form { Text = args[0], Width = 420, Height = 260 };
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
        var next = new Button { Text = "Next", Top = 110, Left = 10 };
        next.Click += (sender, e) => heading.Text = "Next was pressed";
        form.Controls.AddRange(new Control[] { heading, email, password, next });
        if (args.Length > 1)
        {
            var stall = int.Parse(args[1]);
            form.Shown += (sender, e) =>
            {
                System.IO.File.WriteAllText(System.IO.Path.Combine(System.IO.Path.GetTempPath(), args[0] + ".stalled"), "");
                System.Threading.Thread.Sleep(stall);
            };
        }
        var timer = new Timer { Interval = 60000 };
        timer.Tick += (sender, e) => form.Close();
        timer.Start();
        Application.Run(form);
    }
}
