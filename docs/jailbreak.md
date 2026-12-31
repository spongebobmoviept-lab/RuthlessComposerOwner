[Guide](README.md)

# Using an existing certificate (and the Control4 jailbreak)

A Control4 controller only answers a program that shows it a certificate it
trusts. A dealer gets that certificate from Control4. If you are a homeowner
working on your own house, there are two ways to get one.

## Let Ruthless Composer make its own

In homeowner mode the program makes its own certificate and, with your
go-ahead, teaches your controller to trust it. Nothing else is needed, and you
can take the trust back out later from the same place.

## Use the certificate from a jailbreak you already have

If you opened your controller with the community
[Control4 jailbreak](https://github.com/black-ops-drivers/Control4.Jailbreak),
there is nothing to set up. Ruthless Composer finds the certificate the
jailbreak left on your computer, opens it for you, and connects to your
controller on your local network. Just start the program in homeowner mode and
connect — no Settings, no file to find, no password to type.

If the certificate is on another computer, or a different tool put it somewhere
the program does not look, you can still point it at the file by hand:

1. Open **Settings > Certificate**.
2. Point it at the jailbreak's certificate — the `composer.p12` the jailbreak
   made (with the password the jailbreak sets for it), or the certificate and
   its key as two `.pem` files.
3. Connect to your controller on your local network.

Either way, the program connects with that certificate exactly as it is. It
does not sign you in to any account, and it changes nothing on the controller.
A certificate you choose yourself is used instead of the one the program would
otherwise make for itself.

> This works with whatever put the certificate there, not one brand of
> jailbreak. If your controller trusts a certificate and you have it, the
> program can use it.

Tested end to end: a controller opened with the jailbreak, and Ruthless
Composer reading the live system through the jailbreak's certificate.
