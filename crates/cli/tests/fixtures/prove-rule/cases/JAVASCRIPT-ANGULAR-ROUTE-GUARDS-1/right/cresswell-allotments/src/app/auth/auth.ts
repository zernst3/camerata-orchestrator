import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Component, Injectable, inject, signal } from '@angular/core';
import { NonNullableFormBuilder, ReactiveFormsModule, Validators } from '@angular/forms';
import { CanActivateFn, Router } from '@angular/router';
import { catchError, firstValueFrom, of } from 'rxjs';

export interface Member {
  id: string;
  name: string;
  role: 'member' | 'committee' | 'treasurer';
}

/** Who is signed in. The server keeps the session in a cookie and checks each request itself. */
@Injectable({ providedIn: 'root' })
export class Session {
  private readonly http = inject(HttpClient);
  private restored: Promise<void> | null = null;

  readonly member = signal<Member | null>(null);

  /** The member, once the first answer of the server is there. */
  async current(): Promise<Member | null> {
    this.restored ??= this.restore();
    await this.restored;
    return this.member();
  }

  async signIn(email: string, password: string): Promise<void> {
    const member = this.http.post<Member>('/api/session', { email, password });
    this.member.set(await firstValueFrom(member));
  }

  private async restore(): Promise<void> {
    const member = this.http.get<Member>('/api/session').pipe(catchError(() => of(null)));
    this.member.set(await firstValueFrom(member));
  }
}

export const signedIn: CanActivateFn = async () => {
  const router = inject(Router);
  const member = await inject(Session).current();
  return member ? true : router.createUrlTree(['/sign-in']);
};

export const committeeOnly: CanActivateFn = async () => {
  const router = inject(Router);
  const member = await inject(Session).current();
  if (!member) {
    return router.createUrlTree(['/sign-in']);
  }
  return member.role === 'member' ? router.createUrlTree(['/plots']) : true;
};

@Component({
  selector: 'app-sign-in-page',
  imports: [ReactiveFormsModule],
  template: `
    <h1>Cresswell Allotments</h1>
    <form [formGroup]="form" (ngSubmit)="signIn()">
      <label>
        Email
        <input type="email" autocomplete="username" formControlName="email" />
      </label>
      <label>
        Password
        <input type="password" autocomplete="current-password" formControlName="password" />
      </label>
      @if (problem(); as text) {
        <p role="alert">{{ text }}</p>
      }
      <button type="submit" [disabled]="form.invalid || busy()">Sign in</button>
    </form>
  `,
})
export class SignInPage {
  private readonly session = inject(Session);
  private readonly router = inject(Router);

  protected readonly busy = signal(false);
  protected readonly problem = signal('');
  protected readonly form = inject(NonNullableFormBuilder).group({
    email: ['', [Validators.required, Validators.email]],
    password: ['', Validators.required],
  });

  protected async signIn(): Promise<void> {
    const { email, password } = this.form.getRawValue();
    this.busy.set(true);
    this.problem.set('');
    try {
      await this.session.signIn(email, password);
      await this.router.navigateByUrl('/plots');
    } catch (error) {
      const refused = error instanceof HttpErrorResponse && error.status === 401;
      this.problem.set(
        refused
          ? 'That did not work. Check the email address and the password.'
          : 'Signing in does not work right now. Please try again in a few minutes.',
      );
    } finally {
      this.busy.set(false);
    }
  }
}
